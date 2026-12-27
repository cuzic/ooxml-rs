//! Layer 1 oracles: passthrough equality (name, method, CRC-32, compressed
//! bytes), parse-without-edit passthrough, same-path save, refusals.

use std::assert_matches;
use std::io::{Cursor, Read, Write};
use std::path::PathBuf;

use ooxml_core::{Error, LeafStep, Package, ParseOptions, PartNameRequest, PartStateKind, QName, RegistryPlan, RegistryRefusal, RemoveRefusal, XmlDocument};
use zip::ZipArchive;
use zip::write::SimpleFileOptions;

const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../reference/round_trip_corpus/fixture_minimal.xlsx");
const SHEET1: &str = "xl/worksheets/sheet1.xml";
const SML: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";

/// (name, compression method, CRC-32, compressed payload) per entry.
fn entries(bytes: &[u8]) -> Vec<(String, zip::CompressionMethod, u32, Vec<u8>)> {
    let mut ar = ZipArchive::new(Cursor::new(bytes)).unwrap();
    (0..ar.len())
        .map(|i| {
            let mut f = ar.by_index_raw(i).unwrap();
            let mut raw = Vec::new();
            f.read_to_end(&mut raw).unwrap();
            (f.name().unwrap().into_owned(), f.compression(), f.crc32(), raw)
        })
        .collect()
}

fn decompressed(bytes: &[u8], name: &str) -> Vec<u8> {
    let mut ar = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut f = ar.by_name(name).unwrap();
    let mut v = Vec::new();
    f.read_to_end(&mut v).unwrap();
    v
}

fn temp_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ooxml-core-test-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn unchanged_package_is_passed_through() {
    let input = std::fs::read(FIXTURE).unwrap();
    let pkg = Package::from_bytes(input.clone()).unwrap();
    assert!(pkg.part_names().all(|n| pkg.state(n) == Some(PartStateKind::Raw)));
    let out = pkg.to_bytes().unwrap();
    assert_eq!(entries(&out), entries(&input), "name, method, CRC and compressed bytes must match, in order");
}

fn assert_stored_registry_edit(input: &[u8], saved: &[u8], changed: &str) {
    let after = entries(saved);
    for original in entries(input) {
        let updated = after.iter().find(|entry| entry.0 == original.0).unwrap();
        if original.0 == changed {
            assert_eq!(original.1, zip::CompressionMethod::Stored);
            assert_eq!(updated.1, original.1, "{changed}: method changed");
            assert_ne!(updated.3, original.3, "{changed}: edit was not written");
        } else {
            assert_eq!(updated, &original, "{}: passthrough changed", original.0);
        }
    }
}

#[test]
fn editing_real_content_types_keeps_its_stored_method() {
    let input = include_bytes!("../../../reference/fixtures/xlsx/poi/59746_NoRowNums.xlsx");
    let mut pkg = Package::from_bytes(input.as_slice()).unwrap();
    let content_type = "application/vnd.probe+xml";
    let part = pkg.add_part(
        PartNameRequest::Exact("custom/probe.xml".into()),
        content_type,
        XmlDocument::parse(b"<probe/>").unwrap(),
    ).unwrap();

    let saved = pkg.to_bytes().unwrap();
    assert_stored_registry_edit(input, &saved, "[Content_Types].xml");
    let reopened = Package::from_bytes(saved).unwrap();
    assert_eq!(reopened.content_type(&part), Some(content_type));
    assert_eq!(reopened.read_part(&part).unwrap(), b"<probe/>");
}

#[test]
fn editing_real_package_relationships_keeps_its_stored_method() {
    let input = include_bytes!("../../../reference/fixtures/docx/poi-Bug60341.docx");
    let mut pkg = Package::from_bytes(input.as_slice()).unwrap();
    let main = pkg.main_document_part().unwrap().to_owned();
    let relation_type = "urn:probe";
    let id = pkg.add_relationship(
        None,
        relation_type,
        ooxml_core::Target::Part(main.clone()),
    ).unwrap();

    let saved = pkg.to_bytes().unwrap();
    assert_stored_registry_edit(input, &saved, "_rels/.rels");
    let reopened = Package::from_bytes(saved).unwrap();
    let rels = reopened.package_relationships();
    let relation = rels.by_id(&id).unwrap();
    assert_eq!(relation.rel_type, relation_type);
    assert_eq!(rels.resolve(relation).as_deref(), Some(main.as_str()));
}

#[test]
fn explicit_zip_compression_preserves_part_contents() {
    let input = std::fs::read(FIXTURE).unwrap();
    let mut package = Package::from_bytes(input).unwrap();
    package.xml_part(SHEET1).unwrap();
    for (compressed, method) in [(false, zip::CompressionMethod::Stored), (true, zip::CompressionMethod::Deflated)] {
        let bytes = package.to_bytes_with_compression(compressed).unwrap();
        let expected: Vec<_> = package.part_names().collect();
        let actual = entries(&bytes);
        assert_eq!(actual.iter().map(|(name, ..)| name.as_str()).collect::<Vec<_>>(), expected);
        for (name, stored_method, ..) in actual {
            if !name.ends_with('/') {
                assert_eq!(stored_method, method, "{name}");
            }
            assert_eq!(decompressed(&bytes, &name), package.read_part(&name).unwrap(), "{name}");
        }
    }
}

#[test]
fn explicit_deflate_levels_recompress_untouched_parts() {
    let input = std::fs::read(FIXTURE).unwrap();
    let package = Package::from_bytes(input).unwrap();
    let fast = package.to_bytes_with_deflate_level(1).unwrap();
    let dense = package.to_bytes_with_deflate_level(9).unwrap();
    assert_ne!(entries(&fast), entries(&dense));
    for bytes in [&fast, &dense] {
        for (name, method, ..) in entries(bytes) {
            if !name.ends_with('/') {
                assert_eq!(method, zip::CompressionMethod::Deflated, "{name}");
            }
            assert_eq!(decompressed(bytes, &name), package.read_part(&name).unwrap(), "{name}");
        }
    }
}

#[test]
fn parsing_for_inspection_does_not_change_output() {
    let input = std::fs::read(FIXTURE).unwrap();
    let mut pkg = Package::from_bytes(input.clone()).unwrap();
    for name in ["xl/workbook.xml", "xl/sharedStrings.xml", SHEET1] {
        let doc = pkg.xml_part(name).unwrap();
        assert!(!doc.is_dirty());
        assert_eq!(pkg.state(name), Some(PartStateKind::Parsed { dirty: false }));
    }
    assert_eq!(entries(&pkg.to_bytes().unwrap()), entries(&input));
}

#[test]
fn leaf_text_refuses_opc_metadata_without_changing_package_bytes() {
    let input = std::fs::read(FIXTURE).unwrap();
    let mut pkg = Package::from_bytes(input.clone()).unwrap();
    for (part, ns, root, leaf) in [
        ("_rels/.rels", "http://schemas.openxmlformats.org/package/2006/relationships", "Relationships", "Relationship"),
        ("[Content_Types].xml", "http://schemas.openxmlformats.org/package/2006/content-types", "Types", "Default"),
    ] {
        let path = [LeafStep { ns, local: root, index: 0 }, LeafStep { ns, local: leaf, index: 0 }];
        let before = pkg.read_part(part).unwrap();
        let doc = pkg.xml_part_mut(part).unwrap();
        assert!(doc.root().elements().any(|child| child.name().local() == leaf));
        assert_matches!(doc.check_set_leaf_text(&path, "new"), Err(Error::TypedNamespace));
        assert_matches!(doc.set_leaf_text(&path, "new"), Err(Error::TypedNamespace));
        assert!(!doc.is_dirty());
        assert_eq!(pkg.read_part(part).unwrap(), before);
    }
    assert_eq!(pkg.to_bytes().unwrap(), input);
}

#[test]
fn only_the_replaced_part_changes() {
    let input = std::fs::read(FIXTURE).unwrap();
    let mut pkg = Package::from_bytes(input.clone()).unwrap();
    let core = b"<?xml version=\"1.0\"?><cp:coreProperties xmlns:cp=\"urn:x\"/>".to_vec();
    pkg.set_part("docProps/core.xml", core.clone()).unwrap();
    let out = pkg.to_bytes().unwrap();
    let (a, b) = (entries(&input), entries(&out));
    assert_eq!(a.len(), b.len());
    for (x, y) in a.iter().zip(&b) {
        assert_eq!(x.0, y.0, "order preserved");
        if x.0 == "docProps/core.xml" {
            assert_ne!(x.3, y.3);
        } else {
            assert_eq!(x, y, "{} must pass through", x.0);
        }
    }
    assert_eq!(decompressed(&out, "docProps/core.xml"), core);
    assert_matches!(pkg.set_part("xl/new.xml", b"<a/>".to_vec()), Err(Error::NewPartUnsupported(_)));
}

#[test]
fn edited_xml_part_is_reserialized_and_others_pass_through() {
    let input = std::fs::read(FIXTURE).unwrap();
    let mut pkg = Package::from_bytes(input.clone()).unwrap();
    // A generic edit: the root's own attribute (no schema needed for this).
    let doc = pkg.xml_part_mut(SHEET1).unwrap();
    let mut lens = doc.lens_mut::<Worksheet>().unwrap();
    lens.set_attr(QName::new("", "probe"), "1").unwrap();
    assert_eq!(pkg.state(SHEET1), Some(PartStateKind::Parsed { dirty: true }));
    let out = pkg.to_bytes().unwrap();
    for (x, y) in entries(&input).iter().zip(&entries(&out)) {
        if x.0 != SHEET1 {
            assert_eq!(x, y);
        }
    }
    let sheet = String::from_utf8(decompressed(&out, SHEET1)).unwrap();
    assert!(sheet.contains(r#" probe="1">"#), "{sheet}");
}

/// Rebuilds the fixture with the named entries stored and the rest
/// deflated (entry order and contents unchanged).
fn mixed_input(stored: &[&str]) -> Vec<u8> {
    let input = std::fs::read(FIXTURE).unwrap();
    let mut ar = ZipArchive::new(Cursor::new(&input)).unwrap();
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..ar.len() {
        let mut f = ar.by_index(i).unwrap();
        let name = f.name().unwrap().into_owned();
        let mut v = Vec::new();
        f.read_to_end(&mut v).unwrap();
        if name.ends_with('/') {
            w.add_directory(name, SimpleFileOptions::default()).unwrap();
            continue;
        }
        let method = if stored.contains(&name.as_str()) { zip::CompressionMethod::Stored } else { zip::CompressionMethod::Deflated };
        w.start_file(name, SimpleFileOptions::default().compression_method(method)).unwrap();
        w.write_all(&v).unwrap();
    }
    w.finish().unwrap().into_inner()
}

/// Local header bytes (up to the compressed data) per entry, in order.
fn local_headers(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut ar = ZipArchive::new(Cursor::new(bytes)).unwrap();
    (0..ar.len())
        .map(|i| {
            let f = ar.by_index_raw(i).unwrap();
            let (start, end) = (f.header_start() as usize, f.data_start().unwrap() as usize);
            (f.name().unwrap().into_owned(), bytes[start..end].to_vec())
        })
        .collect()
}

#[test]
fn fresh_compression_applies_only_to_rewritten_parts() {
    let input = mixed_input(&["docProps/core.xml"]);
    for compressed in [false, true] {
        let mut pkg = Package::from_bytes(input.clone()).unwrap();
        // one edit (dirty `Parsed`) ...
        pkg.xml_part_mut(SHEET1).unwrap().lens_mut::<Worksheet>().unwrap().set_attr(QName::new("", "probe"), "1").unwrap();
        assert_eq!(pkg.state(SHEET1), Some(PartStateKind::Parsed { dirty: true }));
        // ... one read-only parse (stays clean, must raw-copy) ...
        pkg.xml_part("xl/workbook.xml").unwrap();
        assert_eq!(pkg.state("xl/workbook.xml"), Some(PartStateKind::Parsed { dirty: false }));
        // ... and one added part (detached; registering it also rewrites `[Content_Types].xml`).
        let added = pkg.add_part(
            PartNameRequest::Exact("custom/probe.xml".into()),
            "application/vnd.probe+xml",
            XmlDocument::parse(b"<probe/>").unwrap(),
        ).unwrap();
        assert_eq!(added, "custom/probe.xml");
        assert!(pkg.is_detached(&added));
        assert_eq!(pkg.state("[Content_Types].xml"), Some(PartStateKind::Parsed { dirty: true }));
        let out = pkg.to_bytes_with_fresh_compression(compressed).unwrap();
        let want = if compressed { zip::CompressionMethod::Deflated } else { zip::CompressionMethod::Stored };
        let fresh = [SHEET1, "custom/probe.xml", "[Content_Types].xml"];
        let (before, after) = (entries(&input), entries(&out));
        assert_eq!(after.len(), before.len() + 1);
        assert_eq!(after.last().unwrap().0, "custom/probe.xml");
        for (name, method, ..) in &after {
            if fresh.contains(&name.as_str()) {
                assert_eq!(*method, want, "{name} (compressed={compressed})");
            }
        }
        // untouched parts: method, CRC-32, compressed bytes and local
        // header bytes as in the input, in order.
        for original in &before {
            let updated = after.iter().find(|entry| entry.0 == original.0).unwrap();
            if fresh.contains(&original.0.as_str()) {
                assert_ne!(updated.3, original.3, "{} was not rewritten", original.0);
            } else {
                assert_eq!(updated, original, "{} changed (compressed={compressed})", original.0);
            }
        }
        let (hb, ha) = (local_headers(&input), local_headers(&out));
        assert_eq!(ha.len(), hb.len() + 1);
        for (b, a) in hb.iter().zip(&ha) {
            assert_eq!(a.0, b.0, "order changed");
            if fresh.contains(&a.0.as_str()) {
                continue;
            }
            assert_eq!(a.1, b.1, "{}: local header changed (compressed={compressed})", a.0);
        }
        // the rewritten parts hold the new content
        let reopened = Package::from_bytes(out).unwrap();
        assert_eq!(reopened.read_part("custom/probe.xml").unwrap(), b"<probe/>");
        let sheet = String::from_utf8(reopened.read_part(SHEET1).unwrap()).unwrap();
        assert!(sheet.contains(r#" probe="1""#), "{sheet}");
    }
}

#[test]
fn fresh_compression_of_an_unchanged_package_matches_to_bytes() {
    let input = mixed_input(&["docProps/core.xml"]);
    let pkg = Package::from_bytes(input).unwrap();
    let plain = pkg.to_bytes().unwrap();
    assert_eq!(pkg.to_bytes_with_fresh_compression(false).unwrap(), plain);
    assert_eq!(pkg.to_bytes_with_fresh_compression(true).unwrap(), plain);
}

/// `Worksheet` stand-in: only the root QName matters for `lens_mut`.
enum Worksheet {}
impl ooxml_core::ElementSpec for Worksheet {
    const QNAME: QName = QName::new(SML, "worksheet");
    const SDK_NAME: &'static str = "test:worksheet";
    const ATTRS: &'static [ooxml_core::AttrSpec] = &[];
    const CONTENT: ooxml_core::Content = ooxml_core::Content::Unsupported(&[]);
}

#[test]
fn save_to_the_same_path_is_safe() {
    let dir = temp_dir("same-path");
    let path = dir.join("book.xlsx");
    std::fs::copy(FIXTURE, &path).unwrap();
    let mut pkg = Package::open(&path).unwrap();
    pkg.xml_part_mut(SHEET1).unwrap().lens_mut::<Worksheet>().unwrap().set_attr(QName::new("", "probe"), "2").unwrap();
    pkg.save(&path).unwrap();
    // no temp file left behind
    let names: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(names, ["book.xlsx"]);
    let saved = std::fs::read(&path).unwrap();
    let original = std::fs::read(FIXTURE).unwrap();
    for (x, y) in entries(&original).iter().zip(&entries(&saved)) {
        if x.0 != SHEET1 {
            assert_eq!(x, y, "{} must be copied from the in-memory source", x.0);
        }
    }
    let mut again = Package::open(&path).unwrap();
    let root = again.xml_part(SHEET1).unwrap().root();
    assert_eq!(root.attr(QName::new("", "probe")), Some("2"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn save_to_the_same_path_replaces_destination() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("atomic-save-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("book.xlsx");
    let alias = dir.join("original.xlsx");
    let original = std::fs::read(FIXTURE).unwrap();
    std::fs::write(&path, &original).unwrap();
    std::fs::hard_link(&path, &alias)
        .unwrap_or_else(|err| panic!("cannot hard-link {} to {}: {err}", path.display(), alias.display()));

    let mut pkg = Package::open(&path).unwrap();
    pkg.xml_part_mut(SHEET1).unwrap().lens_mut::<Worksheet>().unwrap().set_attr(QName::new("", "probe"), "2").unwrap();
    pkg.save(&path).unwrap();

    // A rename leaves the alias on the original file. A write in place would change both names.
    assert!(std::fs::read(&alias).unwrap() == original, "hard link to original was overwritten");
    let mut saved = Package::open(&path).unwrap();
    assert_eq!(saved.xml_part(SHEET1).unwrap().root().attr(QName::new("", "probe")), Some("2"));
    let mut names: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|entry| entry.unwrap().file_name()).collect();
    names.sort_unstable();
    assert_eq!(names, ["book.xlsx", "original.xlsx"]);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn save_rename_failure_leaves_destination_and_cleans_up() {
    let dir = temp_dir("save-rename-failure");
    let source = dir.join("source.xlsx");
    let blocked = dir.join("blocked.xlsx");
    let sentinel = blocked.join("keep.txt");
    let original = std::fs::read(FIXTURE).unwrap();
    std::fs::write(&source, &original).unwrap();
    // The parent is writable, but a completed temporary file cannot be
    // renamed over an existing, nonempty directory.
    std::fs::create_dir(&blocked).unwrap();
    std::fs::write(&sentinel, b"keep this").unwrap();

    let mut pkg = Package::open(&source).unwrap();
    let probe = QName::new("", "probe");
    pkg.xml_part_mut(SHEET1).unwrap().lens_mut::<Worksheet>().unwrap().set_attr(probe, "2").unwrap();
    assert_matches!(pkg.save(&blocked), Err(Error::Io(_)));
    assert!(std::fs::read(&source).unwrap() == original);
    assert!(blocked.is_dir());
    assert_eq!(std::fs::read(&sentinel).unwrap(), b"keep this");
    let mut names: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|entry| entry.unwrap().file_name()).collect();
    names.sort_unstable();
    assert_eq!(names, ["blocked.xlsx", "source.xlsx"], "failed save left a temporary sibling");

    let retried = dir.join("retried.xlsx");
    pkg.save(&retried).unwrap();
    let mut reopened = Package::open(&retried).unwrap();
    assert_eq!(reopened.xml_part(SHEET1).unwrap().root().attr(probe), Some("2"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn opc_registries() {
    let pkg = Package::open(FIXTURE).unwrap();
    assert_eq!(pkg.main_document_part().as_deref(), Some("xl/workbook.xml"));
    assert_eq!(
        pkg.content_type(SHEET1),
        Some("application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml")
    );
    assert_eq!(pkg.content_type("_rels/.rels"), Some("application/vnd.openxmlformats-package.relationships+xml"));
    let rels = pkg.relationships("xl/workbook.xml").unwrap();
    let r1 = rels.by_id("rId1").unwrap();
    assert_eq!(rels.resolve(r1).as_deref(), Some(SHEET1));
    assert!(pkg.relationships(SHEET1).unwrap().iter().next().is_none());
    // the generated parts table knows the worksheet relationship
    let ws = ooxml_core::parts::by_relationship_type(&r1.rel_type).next().unwrap();
    assert_eq!(ws.name, "WorksheetPart");
    assert_eq!(ws.root_element, Some("worksheet"));
    assert_eq!(ws.root_namespace, Some(SML));
}

#[test]
fn cfb_is_reported_as_encrypted() {
    let mut cfb = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    cfb.resize(512, 0);
    assert_matches!(Package::from_bytes(cfb), Err(Error::EncryptedPackage));
}

#[test]
fn strict_packages_are_refused() {
    let mut zw = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let o = SimpleFileOptions::default();
    zw.start_file("[Content_Types].xml", o).unwrap();
    zw.write_all(br#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"/>"#).unwrap();
    zw.start_file("_rels/.rels", o).unwrap();
    zw.write_all(
        br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://purl.oclc.org/ooxml/officeDocument/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#,
    )
    .unwrap();
    let bytes = zw.finish().unwrap().into_inner();
    assert_matches!(Package::from_bytes(bytes), Err(Error::StrictNotSupported(_)));
}

/// The docx plan's XXE probe (Apache POI `ExternalEntityInText.docx`): the
/// package opens, the part with the DTD is refused, nothing is fetched, and
/// the untouched part still passes through.
#[test]
fn xxe_probe_part_is_refused() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../reference/fixtures/docx/poi-ExternalEntityInText.docx");
    let input = std::fs::read(path).unwrap();
    let mut pkg = Package::from_bytes(input.clone()).unwrap();
    assert_matches!(pkg.xml_part("word/document.xml"), Err(Error::DtdNotAllowed { .. }));
    assert_eq!(pkg.state("word/document.xml"), Some(PartStateKind::Raw));
    assert_eq!(entries(&pkg.to_bytes().unwrap()), entries(&input));
}

#[test]
fn parsed_part_reads_without_parsing() {
    let mut pkg = Package::open(FIXTURE).unwrap();
    assert!(pkg.parsed_part(SHEET1).is_none(), "raw parts are not parsed by the accessor");
    assert!(pkg.parsed_part("no/such/part.xml").is_none());
    let root_name = pkg.xml_part(SHEET1).unwrap().root().name().local().to_owned();
    assert_eq!(pkg.parsed_part(SHEET1).map(|d| d.root().name().local()), Some(root_name.as_str()));
    assert_eq!(pkg.state(SHEET1), Some(PartStateKind::Parsed { dirty: false }));
    pkg.set_part(SHEET1, b"<x/>".to_vec()).unwrap();
    assert!(pkg.parsed_part(SHEET1).is_none(), "replaced parts have no tree");
}

// ---- remove_part (ADR-0003 §4.3) ----

const SHARED_FORMULAS: &str =
    concat!(env!("CARGO_MANIFEST_DIR"), "/../../reference/fixtures/xlsx/poi/shared_formulas.xlsx");

/// A small package with indented registries, a calcChain and a part that is
/// still referenced by `r:id`.
fn indented_package() -> Vec<u8> {
    let mut zw = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let o = SimpleFileOptions::default();
    let files: [(&str, &str); 6] = [
        (
            "[Content_Types].xml",
            "<?xml version=\"1.0\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\n  <Default Extension=\"xml\" ContentType=\"application/xml\"/>\n  <Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>\n  <Override PartName=\"/xl/calcChain.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.calcChain+xml\"/>\n  <Override PartName=\"/xl/linked.xml\" ContentType=\"application/xml\"/>\n</Types>\n",
        ),
        (
            "_rels/.rels",
            "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>",
        ),
        (
            "xl/_rels/workbook.xml.rels",
            "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\n  <Relationship Id=\"rId1\" Type=\"urn:t\" Target=\"linked.xml\"/>\n  <Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/calcChain\" Target=\"calcChain.xml\"/>\n  <Relationship Id=\"rId3\" Type=\"urn:x\" Target=\"http://example.com/calcChain.xml\" TargetMode=\"External\"/>\n</Relationships>",
        ),
        (
            "xl/workbook.xml",
            "<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><x r:id=\"rId1\"/><y id=\"rId22\"/></workbook>",
        ),
        ("xl/calcChain.xml", "<calcChain xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"/>"),
        ("xl/linked.xml", "<a/>"),
    ];
    for (n, b) in files {
        zw.start_file(n, o).unwrap();
        zw.write_all(b.as_bytes()).unwrap();
    }
    zw.finish().unwrap().into_inner()
}

const CALC_CHAIN: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/calcChain";
const CORE_PROPS: &str = "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties";
const CT_MIN: &str = r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="png" ContentType="image/png"/><Default Extension="vml" ContentType="application/vnd.openxmlformats-officedocument.vmlDrawing"/></Types>"#;
const PKG_RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/></Relationships>"#;

fn zip_of(files: &[(&str, &str)]) -> Vec<u8> {
    let mut zw = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (n, b) in files {
        zw.start_file(*n, SimpleFileOptions::default()).unwrap();
        zw.write_all(b.as_bytes()).unwrap();
    }
    zw.finish().unwrap().into_inner()
}

fn states(pkg: &Package) -> Vec<(String, Option<PartStateKind>)> {
    pkg.part_names().map(|n| (n.to_owned(), pkg.state(n))).collect()
}

/// A refusal changes nothing: same part states, L1 output.
fn assert_refused(pkg: &mut Package, input: &[u8], name: &str, allowed: &[&str], want: impl Fn(&RemoveRefusal) -> bool) {
    let before = states(pkg);
    match pkg.check_remove_part(name, allowed) {
        Err(Error::RemovePartRefused { reason, .. }) => assert!(want(&reason), "check {name}: {reason:?}"),
        r => panic!("check {name}: {r:?}"),
    }
    match pkg.remove_part(name, allowed) {
        Err(Error::RemovePartRefused { reason, .. }) => assert!(want(&reason), "remove {name}: {reason:?}"),
        r => panic!("remove {name}: {r:?}"),
    }
    assert_eq!(states(pkg), before, "{name}: part states unchanged");
    assert_eq!(entries(&pkg.to_bytes().unwrap()), entries(input), "{name}: output unchanged");
}

#[test]
fn remove_part_drops_the_part_its_relationship_and_override_only() {
    let input = std::fs::read(SHARED_FORMULAS).unwrap();
    let mut pkg = Package::from_bytes(input.clone()).unwrap();
    let before = states(&pkg);
    pkg.check_remove_part("xl/calcChain.xml", &[CALC_CHAIN]).unwrap();
    assert_eq!(states(&pkg), before, "a check changes no state");
    let removed = pkg.remove_part("XL/calcchain.XML", &[CALC_CHAIN]).unwrap();
    assert_eq!(removed.relationships, vec![("xl/_rels/workbook.xml.rels".to_owned(), "rId5".to_owned())]);
    assert!(removed.content_type_override);
    assert!(!pkg.contains("xl/calcChain.xml"));
    assert_eq!(pkg.content_type("xl/calcChain.xml"), Some("application/xml"), "only the Default remains");
    assert!(pkg.relationships("xl/workbook.xml").unwrap().by_id("rId5").is_none());
    assert!(pkg.relationships("xl/workbook.xml").unwrap().by_id("rId4").is_some(), "no renumbering");

    let out = pkg.to_bytes().unwrap();
    let (a, b) = (entries(&input), entries(&out));
    let changed = ["[Content_Types].xml", "xl/_rels/workbook.xml.rels"];
    let expect: Vec<_> = a.iter().filter(|e| e.0 != "xl/calcChain.xml").collect();
    assert_eq!(b.len(), expect.len());
    for (x, y) in expect.iter().zip(&b) {
        assert_eq!(x.0, y.0, "order kept");
        if !changed.contains(&x.0.as_str()) {
            assert_eq!(*x, y, "{} must be raw-copied", x.0);
        }
    }
    let ct = String::from_utf8(decompressed(&input, "[Content_Types].xml")).unwrap();
    let override_el = r#"<Override PartName="/xl/calcChain.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.calcChain+xml"/>"#;
    assert_eq!(String::from_utf8(decompressed(&out, "[Content_Types].xml")).unwrap(), ct.replacen(override_el, "", 1));
    let rels = String::from_utf8(decompressed(&input, "xl/_rels/workbook.xml.rels")).unwrap();
    let rel_el = r#"<Relationship Id="rId5" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/calcChain" Target="calcChain.xml"/>"#;
    assert_eq!(String::from_utf8(decompressed(&out, "xl/_rels/workbook.xml.rels")).unwrap(), rels.replacen(rel_el, "", 1));
    let re = Package::from_bytes(out).unwrap();
    assert!(!re.contains("xl/calcChain.xml"));
}

#[test]
fn remove_part_takes_the_preceding_whitespace_with_it() {
    let input = indented_package();
    let mut pkg = Package::from_bytes(input.clone()).unwrap();
    pkg.remove_part("xl/calcChain.xml", &[CALC_CHAIN]).unwrap();
    let out = pkg.to_bytes().unwrap();
    let ct = String::from_utf8(decompressed(&out, "[Content_Types].xml")).unwrap();
    assert_eq!(
        ct,
        "<?xml version=\"1.0\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\n  <Default Extension=\"xml\" ContentType=\"application/xml\"/>\n  <Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>\n  <Override PartName=\"/xl/linked.xml\" ContentType=\"application/xml\"/>\n</Types>\n"
    );
    let rels = String::from_utf8(decompressed(&out, "xl/_rels/workbook.xml.rels")).unwrap();
    assert_eq!(
        rels,
        "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\n  <Relationship Id=\"rId1\" Type=\"urn:t\" Target=\"linked.xml\"/>\n  <Relationship Id=\"rId3\" Type=\"urn:x\" Target=\"http://example.com/calcChain.xml\" TargetMode=\"External\"/>\n</Relationships>",
        "the external relationship with a similar target is kept"
    );
    assert_eq!(decompressed(&out, "_rels/.rels"), decompressed(&input, "_rels/.rels"));
}

#[test]
fn remove_part_refusals_change_nothing() {
    let input = indented_package();
    let mut pkg = Package::from_bytes(input.clone()).unwrap();
    // Still referenced by r:id in the source part (any attribute whose value
    // equals the Id counts; `id="rId22"` is not equal to either Id).
    assert_refused(&mut pkg, &input, "xl/linked.xml", &["urn:t"], |r| {
        matches!(r, RemoveRefusal::StillReferenced { source, id } if source == "xl/workbook.xml" && id == "rId1")
    });
    assert_matches!(pkg.remove_part("xl/missing.xml", &[]), Err(Error::PartNotFound(_)));
    assert_refused(&mut pkg, &input, "[Content_Types].xml", &[], |r| *r == RemoveRefusal::RegistryPart);
    assert_refused(&mut pkg, &input, "xl/_rels/workbook.xml.rels", &[], |r| *r == RemoveRefusal::RegistryPart);
    assert_refused(&mut pkg, &input, "xl/workbook.xml", &[], |r| matches!(r, RemoveRefusal::HasOwnRelationships { .. }));
    // m1: a type the caller did not allow (implicit references by type).
    assert_refused(&mut pkg, &input, "xl/calcChain.xml", &[], |r| matches!(r, RemoveRefusal::RelationshipTypeNotAllowed { rel_type, .. } if rel_type == CALC_CHAIN));
    // m2: a replaced registry that must change.
    let ct = decompressed(&input, "[Content_Types].xml");
    pkg.set_part("[Content_Types].xml", ct).unwrap();
    let replaced = pkg.to_bytes().unwrap();
    assert_refused(&mut pkg, &replaced, "xl/calcChain.xml", &[CALC_CHAIN], |r| matches!(r, RemoveRefusal::RegistryNotEditable { part, .. } if part == "[Content_Types].xml"));
    assert!(pkg.contains("xl/calcChain.xml"));
}

/// M1: VML `o:relid` and escaped values are references too.
#[test]
fn remove_part_sees_every_reference_form() {
    let vml = zip_of(&[
        ("[Content_Types].xml", CT_MIN),
        ("_rels/.rels", PKG_RELS),
        ("xl/workbook.xml", "<w/>"),
        ("docProps/core.xml", "<c/>"),
        ("xl/drawings/vmlDrawing1.vml", r#"<xml xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office"><v:shape><v:imagedata o:relid="rId1" o:title=""/></v:shape></xml>"#),
        ("xl/drawings/_rels/vmlDrawing1.vml.rels", r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="urn:image" Target="../media/image1.png"/></Relationships>"#),
        ("xl/media/image1.png", "PNG"),
    ]);
    let mut pkg = Package::from_bytes(vml.clone()).unwrap();
    assert_refused(&mut pkg, &vml, "xl/media/image1.png", &["urn:image"], |r| matches!(r, RemoveRefusal::StillReferenced { id, .. } if id == "rId1"));
    for src in [
        r#"<w xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><x r:id="rId&#57;"/></w>"#,
        r#"<w xmlns:r="http://purl.oclc.org/ooxml/officeDocument/relationships"><x r:id="rId9"/></w>"#,
        r#"<w><x anything="rId9"/></w>"#,
    ] {
        let b = zip_of(&[
            ("[Content_Types].xml", CT_MIN),
            ("_rels/.rels", PKG_RELS),
            ("docProps/core.xml", "<c/>"),
            ("xl/workbook.xml", src),
            ("xl/_rels/workbook.xml.rels", r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId9" Type="urn:x" Target="linked.xml"/></Relationships>"#),
            ("xl/linked.xml", "<c/>"),
        ]);
        let mut pkg = Package::from_bytes(b.clone()).unwrap();
        assert_refused(&mut pkg, &b, "xl/linked.xml", &["urn:x"], |r| matches!(r, RemoveRefusal::StillReferenced { id, .. } if id == "rId9"));
    }
    // A source that is not XML cannot be shown reference-free.
    let b = zip_of(&[
        ("[Content_Types].xml", CT_MIN),
        ("_rels/.rels", PKG_RELS),
        ("docProps/core.xml", "<c/>"),
        ("xl/workbook.xml", "\u{1}binary<<"),
        ("xl/_rels/workbook.xml.rels", r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId9" Type="urn:x" Target="linked.xml"/></Relationships>"#),
        ("xl/linked.xml", "<c/>"),
    ]);
    let mut pkg = Package::from_bytes(b.clone()).unwrap();
    assert_refused(&mut pkg, &b, "xl/linked.xml", &["urn:x"], |r| matches!(r, RemoveRefusal::SourceNotScannable { .. }));
}

/// M2 + m6: `_rels/.rels` edited through a lens, then a removal from it:
/// no panic, and the package relationship cache is updated.
#[test]
fn remove_part_from_package_rels_after_a_lens_edit() {
    let b = zip_of(&[("[Content_Types].xml", CT_MIN), ("_rels/.rels", PKG_RELS), ("xl/workbook.xml", "<w/>"), ("docProps/core.xml", "<c/>")]);
    // plain case: the cache loses rId2
    let mut pkg = Package::from_bytes(b.clone()).unwrap();
    assert!(pkg.package_relationships().by_id("rId2").is_some());
    pkg.remove_part("docProps/core.xml", &[CORE_PROPS]).unwrap();
    assert!(pkg.package_relationships().by_id("rId2").is_none(), "package_rels cache updated");
    assert!(pkg.package_relationships().by_id("rId1").is_some());
    assert_eq!(pkg.main_document_part().as_deref(), Some("xl/workbook.xml"));
    let out = pkg.to_bytes().unwrap();
    assert!(!String::from_utf8(decompressed(&out, "_rels/.rels")).unwrap().contains("rId2"));
    // after a lens edit that leaves another Relationship without Type
    let mut pkg = Package::from_bytes(b).unwrap();
    {
        let d = pkg.xml_part_mut("_rels/.rels").unwrap();
        let mut root = d.lens_mut::<Rels>().unwrap();
        root.nth_child_mut::<Rel>(0).unwrap().remove_attr(QName::new("", "Type")).unwrap();
    }
    pkg.check_remove_part("docProps/core.xml", &[CORE_PROPS]).unwrap();
    pkg.remove_part("docProps/core.xml", &[CORE_PROPS]).unwrap();
    assert!(!pkg.contains("docProps/core.xml"));
}

/// m2/m3/m4/m5: an unrelated broken `.rels` does not block; case-insensitive
/// own `.rels`; every duplicate Override goes; several relationships to the
/// part in one and in several `.rels` parts all go.
#[test]
fn remove_part_edge_cases() {
    let b = zip_of(&[
        ("[Content_Types].xml", r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/calcChain.xml" ContentType="a/b"/><Override PartName="/XL/calcchain.xml" ContentType="a/c"/></Types>"#),
        ("_rels/.rels", PKG_RELS),
        ("xl/workbook.xml", "<w/>"),
        ("docProps/core.xml", "<c/>"),
        ("xl/_rels/workbook.xml.rels", r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId8" Type="urn:x" Target="calcChain.xml"/><Relationship Id="rId9" Type="urn:x" Target="/xl/calcChain.xml"/></Relationships>"#),
        ("docProps/_rels/core.xml.rels", r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="urn:x" Target="../xl/calcChain.xml"/></Relationships>"#),
        ("xl/calcChain.xml", "<c/>"),
        ("zz/_rels/orphan.xml.rels", "<notRels/>"),
        ("xl/foo.xml", "<f/>"),
        ("xl/_rels/FOO.xml.rels", r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"/>"#),
    ]);
    let mut pkg = Package::from_bytes(b.clone()).unwrap();
    assert_refused(&mut pkg, &b, "xl/foo.xml", &[], |r| matches!(r, RemoveRefusal::HasOwnRelationships { rels } if rels == "xl/_rels/FOO.xml.rels"));
    let removed = pkg.remove_part("xl/calcChain.xml", &["urn:x"]).unwrap();
    assert_eq!(removed.relationships.len(), 3);
    assert_eq!(pkg.content_type("xl/calcChain.xml"), Some("application/xml"), "both overrides gone (cache)");
    let out = pkg.to_bytes().unwrap();
    let ct = String::from_utf8(decompressed(&out, "[Content_Types].xml")).unwrap();
    assert!(!ct.to_ascii_lowercase().contains("calcchain"), "{ct}");
    for r in ["xl/_rels/workbook.xml.rels", "docProps/_rels/core.xml.rels"] {
        assert!(!String::from_utf8(decompressed(&out, r)).unwrap().contains("Relationship "), "{r}");
    }
    assert_eq!(decompressed(&out, "zz/_rels/orphan.xml.rels"), b"<notRels/>");
    // A broken .rels that names the part's file blocks (it might refer to it).
    let b2 = zip_of(&[
        ("[Content_Types].xml", CT_MIN),
        ("_rels/.rels", PKG_RELS),
        ("xl/workbook.xml", "<w/>"),
        ("docProps/core.xml", "<c/>"),
        ("xl/calcChain.xml", "<c/>"),
        ("zz/_rels/orphan.xml.rels", "<broken calcChain.xml"),
    ]);
    let mut pkg = Package::from_bytes(b2.clone()).unwrap();
    assert_refused(&mut pkg, &b2, "xl/calcChain.xml", &[CALC_CHAIN], |r| matches!(r, RemoveRefusal::RegistryNotEditable { part, .. } if part == "zz/_rels/orphan.xml.rels"));
}

const PR_NS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
enum Rels {}
enum Rel {}
impl ooxml_core::ElementSpec for Rels {
    const QNAME: QName = QName::new(PR_NS, "Relationships");
    const SDK_NAME: &'static str = "test:Relationships";
    const ATTRS: &'static [ooxml_core::AttrSpec] = &[];
    const CONTENT: ooxml_core::Content = ooxml_core::Content::Slots(&[ooxml_core::Slot {
        names: &[QName::new(PR_NS, "Relationship")],
        wildcard: None,
        max_each: None,
        max_total: None,
    }]);
}
impl ooxml_core::ElementSpec for Rel {
    const QNAME: QName = QName::new(PR_NS, "Relationship");
    const SDK_NAME: &'static str = "test:Relationship";
    const ATTRS: &'static [ooxml_core::AttrSpec] = &[];
    const CONTENT: ooxml_core::Content = ooxml_core::Content::Empty;
}
impl ooxml_core::ChildOf<Rels> for Rel {}

fn wb_rels_to(target: &str, extra: &str) -> String {
    format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId2" Type="{CALC_CHAIN}" Target="{target}"{extra}/></Relationships>"#)
}

/// Round 2 N1: OPC part-name equivalence. A `_RELS` folder in another case
/// is a relationships folder; targets match after percent-decoding and ASCII
/// case folding. No relationship to the removed part survives an `Ok`.
#[test]
fn remove_part_uses_opc_part_name_equivalence() {
    for (rels, entry, target) in [
        ("xl/_rels/workbook.xml.rels", "xl/calcChain.xml", "calc%43hain.xml"),
        ("xl/_rels/workbook.xml.rels", "xl/calc%E7%94%BB.xml", "calc画.xml"),
        ("xl/_rels/workbook.xml.rels", "xl/calc画.xml", "calc%E7%94%BB.xml"),
        ("xl/_rels/workbook.xml.rels", "xl/calcChain.xml", "CALCCHAIN.xml"),
        ("xl/_RELS/workbook.xml.rels", "xl/calcChain.xml", "calcChain.xml"),
    ] {
        let r = wb_rels_to(target, "");
        let b = zip_of(&[("[Content_Types].xml", CT_MIN), ("_rels/.rels", PKG_RELS), ("xl/workbook.xml", "<w/>"), (rels, &r), (entry, "<c/>")]);
        let mut pkg = Package::from_bytes(b).unwrap();
        let removed = pkg.remove_part(entry, &[CALC_CHAIN]).unwrap();
        assert_eq!(removed.relationships, vec![(rels.to_owned(), "rId2".to_owned())], "{rels} {entry} {target}");
        let out = pkg.to_bytes().unwrap();
        assert!(!String::from_utf8(decompressed(&out, rels)).unwrap().contains("rId2"), "{entry} {target}");
    }
}

/// Round 2 N1/N4: an external relationship with the same target text is
/// never removed (mutant J).
#[test]
fn remove_part_keeps_external_relationships_with_the_same_target() {
    let r = format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId2" Type="{CALC_CHAIN}" Target="calcChain.xml"/><Relationship Id="rId3" Type="urn:ext" Target="calcChain.xml" TargetMode="External"/></Relationships>"#
    );
    let b = zip_of(&[("[Content_Types].xml", CT_MIN), ("_rels/.rels", PKG_RELS), ("xl/workbook.xml", "<w/>"), ("xl/_rels/workbook.xml.rels", &r), ("xl/calcChain.xml", "<c/>")]);
    let mut pkg = Package::from_bytes(b).unwrap();
    let removed = pkg.remove_part("xl/calcChain.xml", &[CALC_CHAIN]).unwrap();
    assert_eq!(removed.relationships.len(), 1);
    let out = String::from_utf8(decompressed(&pkg.to_bytes().unwrap(), "xl/_rels/workbook.xml.rels")).unwrap();
    assert!(out.contains("rId3") && !out.contains("rId2"), "{out}");
}

/// Round 2 N4: a Replaced `.rels` that still holds a relationship to the
/// part is refused (mutant I: without the guard the part would go and the
/// relationship would stay); a source with a DTD is not scannable (mutant H).
#[test]
fn remove_part_guards_replaced_rels_and_dtd_sources() {
    let r = wb_rels_to("calcChain.xml", "");
    let b = zip_of(&[("[Content_Types].xml", CT_MIN), ("_rels/.rels", PKG_RELS), ("xl/workbook.xml", "<w/>"), ("xl/_rels/workbook.xml.rels", &r), ("xl/calcChain.xml", "<c/>")]);
    let mut pkg = Package::from_bytes(b).unwrap();
    pkg.set_part("xl/_rels/workbook.xml.rels", r.clone()).unwrap();
    let replaced = pkg.to_bytes().unwrap();
    assert_refused(&mut pkg, &replaced, "xl/calcChain.xml", &[CALC_CHAIN], |x| {
        matches!(x, RemoveRefusal::RegistryNotEditable { part, .. } if part == "xl/_rels/workbook.xml.rels")
    });
    let b = zip_of(&[
        ("[Content_Types].xml", CT_MIN),
        ("_rels/.rels", PKG_RELS),
        ("xl/workbook.xml", "<!DOCTYPE w><w/>"),
        ("xl/_rels/workbook.xml.rels", &r),
        ("xl/calcChain.xml", "<c/>"),
    ]);
    let mut pkg = Package::from_bytes(b.clone()).unwrap();
    assert_refused(&mut pkg, &b, "xl/calcChain.xml", &[CALC_CHAIN], |x| matches!(x, RemoveRefusal::SourceNotScannable { .. }));
}

/// Round 2 N2: only the root `_rels/.rels` holds package relationships; a
/// nested `foo/_rels/.rels` must not touch the package-relationships cache.
#[test]
fn remove_part_nested_dot_rels_is_not_the_package() {
    let b = zip_of(&[
        ("[Content_Types].xml", CT_MIN),
        ("_rels/.rels", PKG_RELS),
        ("xl/workbook.xml", "<w/>"),
        ("docProps/core.xml", "<c/>"),
        ("foo/_rels/.rels", r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="urn:x" Target="/x.xml"/></Relationships>"#),
        ("x.xml", "<x/>"),
    ]);
    let mut pkg = Package::from_bytes(b).unwrap();
    pkg.remove_part("x.xml", &["urn:x"]).unwrap();
    assert_eq!(pkg.main_document_part().as_deref(), Some("xl/workbook.xml"));
    assert_eq!(pkg.package_relationships().iter().count(), 2);
    let out = pkg.to_bytes().unwrap();
    assert!(!String::from_utf8(decompressed(&out, "foo/_rels/.rels")).unwrap().contains("rId1"));
}

/// Round 2 N5: Strict and Transitional calcChain types are distinct strings.
#[test]
fn calc_chain_relationship_types() {
    use ooxml_core::opc::{REL_CALC_CHAIN, REL_CALC_CHAIN_STRICT};
    assert_eq!(REL_CALC_CHAIN, CALC_CHAIN);
    let rs = format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId2" Type="{REL_CALC_CHAIN_STRICT}" Target="calcChain.xml"/></Relationships>"#);
    let b = zip_of(&[("[Content_Types].xml", CT_MIN), ("_rels/.rels", PKG_RELS), ("xl/workbook.xml", "<w/>"), ("xl/_rels/workbook.xml.rels", &rs), ("xl/calcChain.xml", "<c/>")]);
    let pkg = Package::from_bytes(b).unwrap();
    assert_matches!(pkg.check_remove_part("xl/calcChain.xml", &[REL_CALC_CHAIN]), Err(Error::RemovePartRefused { reason: RemoveRefusal::RelationshipTypeNotAllowed { .. }, .. }));
    pkg.check_remove_part("xl/calcChain.xml", &[REL_CALC_CHAIN, REL_CALC_CHAIN_STRICT]).unwrap();
}

const IMAGE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image";

fn sheet_with_image(sheet_entry: &str, sheet_rels: &str, target: &str, id: &str) -> Vec<u8> {
    let rels = format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="{id}" Type="{IMAGE}" Target="{target}"/></Relationships>"#);
    zip_of(&[
        ("[Content_Types].xml", CT_MIN),
        ("_rels/.rels", PKG_RELS),
        ("xl/workbook.xml", "<w/>"),
        (sheet_entry, r#"<ws xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><pic r:embed="rId1"/></ws>"#),
        (sheet_rels, &rels),
        ("xl/media/i.png", "PNG"),
    ])
}

/// Round 3 N7 (a): the source part of a `.rels` is found under OPC
/// equivalence (percent-encoded entry vs IRI `.rels` name, both ways), so
/// its `r:embed` is seen; likewise a part's own `.rels` (R1, R2).
#[test]
fn remove_part_finds_sources_under_part_name_equivalence() {
    for (sheet, rels) in [("xl/sheet%E7%94%BB.xml", "xl/_rels/sheet画.xml.rels"), ("xl/sheet画.xml", "xl/_rels/sheet%E7%94%BB.xml.rels")] {
        let b = sheet_with_image(sheet, rels, "media/i.png", "rId1");
        let mut pkg = Package::from_bytes(b.clone()).unwrap();
        assert_refused(&mut pkg, &b, "xl/media/i.png", &[IMAGE], |r| matches!(r, RemoveRefusal::StillReferenced { id, .. } if id == "rId1"));
        assert_refused(&mut pkg, &b, sheet, &[], |r| matches!(r, RemoveRefusal::HasOwnRelationships { .. }));
    }
}

/// Round 3 N7 (b), (c): XML whitespace around `Target` and `Id` collapses
/// (xsd:anyURI, xsd:ID): such a relationship still points at the part, and
/// its Id is still referenced (R5, R10).
#[test]
fn remove_part_trims_target_and_id() {
    for (target, id) in [(" media/i.png", "rId1"), ("media/i.png&#10;", "rId1"), ("media/i.png", " rId1 ")] {
        let b = sheet_with_image("xl/sheet.xml", "xl/_rels/sheet.xml.rels", target, id);
        let mut pkg = Package::from_bytes(b.clone()).unwrap();
        assert_refused(&mut pkg, &b, "xl/media/i.png", &[IMAGE], |r| matches!(r, RemoveRefusal::StillReferenced { .. }));
    }
    for target in [" calcChain.xml", "calcChain.xml "] {
        let r = wb_rels_to(target, "");
        let b = zip_of(&[("[Content_Types].xml", CT_MIN), ("_rels/.rels", PKG_RELS), ("xl/workbook.xml", "<w/>"), ("xl/_rels/workbook.xml.rels", &r), ("xl/calcChain.xml", "<c/>")]);
        let mut pkg = Package::from_bytes(b).unwrap();
        assert_eq!(pkg.remove_part("xl/calcChain.xml", &[CALC_CHAIN]).unwrap().relationships.len(), 1, "{target:?}");
    }
}

/// Round 3 N7 safety net: a `.rels` that mentions the part's file name in a
/// spelling that does not resolve to it refuses the removal.
#[test]
fn remove_part_refuses_unresolved_mentions() {
    for target in ["xl\\calcChain.xml", "%2E/calcChain.xml"] {
        let r = wb_rels_to(target, "");
        let b = zip_of(&[("[Content_Types].xml", CT_MIN), ("_rels/.rels", PKG_RELS), ("xl/workbook.xml", "<w/>"), ("xl/_rels/workbook.xml.rels", &r), ("xl/calcChain.xml", "<c/>")]);
        let mut pkg = Package::from_bytes(b.clone()).unwrap();
        assert_refused(&mut pkg, &b, "xl/calcChain.xml", &[CALC_CHAIN], |x| matches!(x, RemoveRefusal::UnresolvedMention { .. }));
    }
}

/// Round 3 N8: entries equal under percent-decoding are a duplicate part
/// (refused at open); a percent-encoded Override is removed from the XML
/// and from the cache (R3, R4, mutant Y).
#[test]
fn percent_equivalent_names() {
    let b = zip_of(&[("[Content_Types].xml", CT_MIN), ("_rels/.rels", PKG_RELS), ("xl/a画.xml", "<a/>"), ("xl/a%E7%94%BB.xml", "<a/>")]);
    assert_matches!(Package::from_bytes(b), Err(Error::Package(_)));
    let ct = r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/c%E7%94%BB.xml" ContentType="urn:B"/></Types>"#;
    let b = zip_of(&[("[Content_Types].xml", ct), ("_rels/.rels", PKG_RELS), ("xl/workbook.xml", "<w/>"), ("xl/c画.xml", "<c/>")]);
    let mut pkg = Package::from_bytes(b).unwrap();
    let removed = pkg.remove_part("xl/c画.xml", &[]).unwrap();
    assert!(removed.content_type_override);
    assert!(pkg.content_types().overrides().is_empty(), "cache: {:?}", pkg.content_types().overrides());
    assert!(!String::from_utf8(decompressed(&pkg.to_bytes().unwrap(), "[Content_Types].xml")).unwrap().contains("Override"));
}

/// Round 3 N9 (mutant Z): a relative target in a nested `dir/_rels/.rels`
/// resolves against `dir`.
#[test]
fn nested_dot_rels_relative_target() {
    let b = zip_of(&[
        ("[Content_Types].xml", CT_MIN),
        ("_rels/.rels", PKG_RELS),
        ("xl/workbook.xml", "<w/>"),
        ("foo/_rels/.rels", r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="urn:x" Target="x.xml"/></Relationships>"#),
        ("foo/x.xml", "<x/>"),
    ]);
    let mut pkg = Package::from_bytes(b).unwrap();
    let removed = pkg.remove_part("foo/x.xml", &["urn:x"]).unwrap();
    assert_eq!(removed.relationships, vec![("foo/_rels/.rels".to_owned(), "rId1".to_owned())]);
}

fn calc_chain_pkg(rels: &str, extra: &[(&str, &str)]) -> Vec<u8> {
    let mut files = vec![
        ("[Content_Types].xml", CT_MIN),
        ("_rels/.rels", PKG_RELS),
        ("xl/workbook.xml", r#"<w xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><x r:id="rId3"/></w>"#),
        ("xl/_rels/workbook.xml.rels", rels),
        ("xl/calcChain.xml", "<c/>"),
    ];
    files.extend_from_slice(extra);
    zip_of(&files)
}

fn rels_of(items: &str) -> String {
    format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{items}</Relationships>"#)
}

/// Round 4 N12: the safety net works per relationship on the parsed tree:
/// also when another relationship in the same `.rels` matches (S1), and for
/// file names written with character references (S2) or percent-encoding
/// (mutants AH, AK).
#[test]
fn safety_net_is_per_relationship() {
    for odd in [r#"xl\calcChain.xml"#, "%2E/calcChain.xml", r#"xl\calc&#67;hain.xml"#, "%2E/calc&#x43;hain.xml", r#"xl\calc%43hain.xml"#] {
        let r = rels_of(&format!(
            r#"<Relationship Id="rId2" Type="{CALC_CHAIN}" Target="calcChain.xml"/><Relationship Id="rId3" Type="{CALC_CHAIN}" Target="{odd}"/>"#
        ));
        let b = calc_chain_pkg(&r, &[]);
        let mut pkg = Package::from_bytes(b.clone()).unwrap();
        assert_refused(&mut pkg, &b, "xl/calcChain.xml", &[CALC_CHAIN], |x| matches!(x, RemoveRefusal::UnresolvedMention { .. }));
    }
    // a percent-encoded part name, spelled as an IRI with a backslash
    let r = rels_of(r#"<Relationship Id="rId9" Type="urn:x" Target="xl\c画.xml"/>"#);
    let b = zip_of(&[("[Content_Types].xml", CT_MIN), ("_rels/.rels", PKG_RELS), ("xl/workbook.xml", "<w/>"), ("xl/_rels/workbook.xml.rels", &r), ("xl/c%E7%94%BB.xml", "<c/>")]);
    let mut pkg = Package::from_bytes(b.clone()).unwrap();
    assert_refused(&mut pkg, &b, "xl/c%E7%94%BB.xml", &["urn:x"], |x| matches!(x, RemoveRefusal::UnresolvedMention { .. }));
}

/// Round 4 N13: no false refusals for another existing part with the same
/// file name, an external target, a type URI containing the name, or a
/// directory entry; calcChain is unaffected.
#[test]
fn safety_net_does_not_over_refuse() {
    let r = rels_of(&format!(
        r#"<Relationship Id="rId2" Type="{CALC_CHAIN}" Target="calcChain.xml"/><Relationship Id="rId4" Type="urn:x" Target="other/calcChain.xml"/><Relationship Id="rId5" Type="urn:x" Target="http://example.com/calcChain.xml" TargetMode="External"/>"#
    ));
    let b = calc_chain_pkg(&r, &[("xl/other/calcChain.xml", "<c/>"), ("zz/_rels/z.xml.rels", r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="urn:x" Target="http://example.com/calcChain.xml" TargetMode="External"/></Relationships>"#)]);
    let mut pkg = Package::from_bytes(b).unwrap();
    assert_eq!(pkg.remove_part("xl/calcChain.xml", &[CALC_CHAIN]).unwrap().relationships.len(), 1);
    // a type URI ending in the part's (extension-less) file name
    let r = rels_of(r#"<Relationship Id="rId7" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/a.png"/>"#);
    let b = zip_of(&[("[Content_Types].xml", CT_MIN), ("_rels/.rels", PKG_RELS), ("xl/workbook.xml", "<w/>"), ("xl/_rels/workbook.xml.rels", &r), ("xl/media/a.png", "P"), ("xl/x/image", "I")]);
    let mut pkg = Package::from_bytes(b).unwrap();
    pkg.remove_part("xl/x/image", &[]).unwrap();
    // a directory entry
    let b = zip_of(&[("[Content_Types].xml", CT_MIN), ("_rels/.rels", PKG_RELS), ("xl/workbook.xml", "<w/>"), ("xl/", "")]);
    let mut pkg = Package::from_bytes(b).unwrap();
    pkg.remove_part("xl/", &[]).unwrap();
}

/// Round 4 N14 / round 5 N17: `%5Frels` / `.rel%73` spellings (invalid OPC
/// names) are relationships parts after decoding; their source cannot be
/// attributed reliably, so one that mentions the part refuses the removal,
/// consistently with `HasOwnRelationships`.
#[test]
fn percent_encoded_rels_names_are_scanned() {
    for rels in ["xl/%5Frels/sheet.xml.rels", "xl/_rels/sheet.xml.rel%73"] {
        let b = sheet_with_image("xl/sheet.xml", rels, "media/i.png", "rId1");
        let mut pkg = Package::from_bytes(b.clone()).unwrap();
        assert_refused(&mut pkg, &b, "xl/media/i.png", &[IMAGE], |r| matches!(r, RemoveRefusal::RegistryNotEditable { .. }));
        assert_refused(&mut pkg, &b, "xl/sheet.xml", &[], |r| matches!(r, RemoveRefusal::HasOwnRelationships { .. }));
    }
}

/// Round 4 N15: whitespace around `TargetMode` (AI) and `Type` (AJ) is
/// collapsed; a padded `Id` in the package `.rels` leaves the cache (AD).
#[test]
fn padded_attributes() {
    let r = rels_of(&format!(
        r#"<Relationship Id="rId2" Type=" {CALC_CHAIN} " Target="calcChain.xml"/><Relationship Id="rId5" Type="urn:e" Target="calcChain.xml" TargetMode=" External "/>"#
    ));
    let b = calc_chain_pkg(&r, &[]);
    let mut pkg = Package::from_bytes(b).unwrap();
    let removed = pkg.remove_part("xl/calcChain.xml", &[CALC_CHAIN]).unwrap();
    assert_eq!(removed.relationships, vec![("xl/_rels/workbook.xml.rels".to_owned(), "rId2".to_owned())]);
    let pkg_rels = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/><Relationship Id=" rId2 " Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/></Relationships>"#;
    let b = zip_of(&[("[Content_Types].xml", CT_MIN), ("_rels/.rels", pkg_rels), ("xl/workbook.xml", "<w/>"), ("docProps/core.xml", "<c/>")]);
    let mut pkg = Package::from_bytes(b).unwrap();
    pkg.remove_part("docProps/core.xml", &[CORE_PROPS]).unwrap();
    assert_eq!(pkg.package_relationships().iter().count(), 1, "the padded Id left the cache");
}

/// Round 4 N11: the duplicate-name check at open is linear (small always-on
/// size; the 50k version below is ignored by default).
fn open_many(n: usize) -> std::time::Duration {
    let mut zw = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let o = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, body) in [("[Content_Types].xml", CT_MIN), ("_rels/.rels", PKG_RELS)] {
        zw.start_file(name, o).unwrap();
        zw.write_all(body.as_bytes()).unwrap();
    }
    for i in 0..n {
        zw.start_file(format!("x/p{i}.xml"), o).unwrap();
    }
    let b = zw.finish().unwrap().into_inner();
    let t = std::time::Instant::now();
    Package::from_bytes(b).unwrap();
    t.elapsed()
}

#[test]
fn open_duplicate_check_is_linear_small() {
    let d = open_many(5_000);
    assert!(d < std::time::Duration::from_secs(5), "{d:?}");
}

#[test]
#[ignore = "timing: run with --release --ignored"]
fn open_duplicate_check_is_linear_50k() {
    let d = open_many(50_000);
    println!("open with 50,000 entries: {d:?}");
    assert!(d < std::time::Duration::from_secs(2), "{d:?}");
}


/// Round 5 N17: the source part and the base folder come from the raw
/// `.rels` name: `%25` (an encoded `%`) is decoded once, not twice.
#[test]
fn source_and_base_are_derived_from_the_raw_name() {
    // source xl/a%2541.xml (the character name `a%41.xml`) still refers to rId1
    let b = sheet_with_image("xl/a%2541.xml", "xl/_rels/a%2541.xml.rels", "media/i.png", "rId1");
    let mut pkg = Package::from_bytes(b.clone()).unwrap();
    assert_refused(&mut pkg, &b, "xl/media/i.png", &[IMAGE], |r| {
        matches!(r, RemoveRefusal::StillReferenced { source, id } if source == "xl/a%2541.xml" && id == "rId1")
    });
    // a folder x%2541/: the relative target resolves inside it and is removed
    let rels = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="urn:x" Target="media/i.png"/></Relationships>"#;
    let b = zip_of(&[
        ("[Content_Types].xml", CT_MIN),
        ("_rels/.rels", PKG_RELS),
        ("xl/workbook.xml", "<w/>"),
        ("x%2541/s.xml", "<s/>"),
        ("x%2541/_rels/s.xml.rels", rels),
        ("x%2541/media/i.png", "P"),
    ]);
    let mut pkg = Package::from_bytes(b).unwrap();
    let removed = pkg.remove_part("x%2541/media/i.png", &["urn:x"]).unwrap();
    assert_eq!(removed.relationships, vec![("x%2541/_rels/s.xml.rels".to_owned(), "rId1".to_owned())]);
}

/// Round 5 N18: a `.rels` whose source name contains `%2F` is still a
/// relationships part (recognised on the raw name) and its relationships are
/// scanned.
#[test]
fn rels_of_a_source_with_percent_2f_are_scanned() {
    let b = sheet_with_image("xl/a%2Fb.xml", "xl/_rels/a%2Fb.xml.rels", "media/i.png", "rId1");
    let mut pkg = Package::from_bytes(b.clone()).unwrap();
    assert_refused(&mut pkg, &b, "xl/media/i.png", &[IMAGE], |r| matches!(r, RemoveRefusal::StillReferenced { .. }));
}

/// Round 5 N19: the remaining mutant gaps (AH, AM, AP, AQ, AT).
#[test]
fn round5_gaps() {
    // AH: an unreadable .rels mentioning the part percent-encoded refuses
    let b = calc_chain_pkg(&rels_of(""), &[("zz/_rels/z.xml.rels", "<broken calc%43hain.xml")]);
    let mut pkg = Package::from_bytes(b.clone()).unwrap();
    assert_refused(&mut pkg, &b, "xl/calcChain.xml", &[CALC_CHAIN], |x| matches!(x, RemoveRefusal::RegistryNotEditable { .. }));
    // AM: `%+1` is not an escape, so these two names are distinct parts
    let b = zip_of(&[("[Content_Types].xml", CT_MIN), ("_rels/.rels", PKG_RELS), ("x/a%+1.xml", "<a/>"), ("x/a%01.xml", "<a/>")]);
    Package::from_bytes(b).unwrap();
    // AP: a directory entry is not refused by a target ending in `/`
    let r = rels_of(r#"<Relationship Id="rId9" Type="urn:x" Target="other/"/>"#);
    let b = zip_of(&[("[Content_Types].xml", CT_MIN), ("_rels/.rels", PKG_RELS), ("xl/workbook.xml", "<w/>"), ("xl/_rels/workbook.xml.rels", &r), ("xl/sub/", "")]);
    Package::from_bytes(b).unwrap().remove_part("xl/sub/", &[]).unwrap();
    // AQ: nor by an unreadable .rels
    let b = zip_of(&[("[Content_Types].xml", CT_MIN), ("_rels/.rels", PKG_RELS), ("xl/workbook.xml", "<w/>"), ("zz/_rels/z.xml.rels", "<broken"), ("xl/sub/", "")]);
    Package::from_bytes(b).unwrap().remove_part("xl/sub/", &[]).unwrap();
    // AT: a `%5Frels` relationships part is itself a registry part
    let b = zip_of(&[("[Content_Types].xml", CT_MIN), ("_rels/.rels", PKG_RELS), ("xl/workbook.xml", "<w/>"), ("xl/%5Frels/x.xml.rels", "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"/>")]);
    let mut pkg = Package::from_bytes(b.clone()).unwrap();
    assert_refused(&mut pkg, &b, "xl/%5Frels/x.xml.rels", &[], |x| *x == RemoveRefusal::RegistryPart);
}

#[test]
fn reset_part_forgets_edits_and_raw_copies() {
    let input = std::fs::read(FIXTURE).unwrap();
    let mut pkg = Package::from_bytes(input.clone()).unwrap();
    pkg.xml_part_mut(SHEET1).unwrap().lens_mut::<Worksheet>().unwrap().set_attr(QName::new("", "probe"), "1").unwrap();
    assert_eq!(pkg.state(SHEET1), Some(PartStateKind::Parsed { dirty: true }));
    pkg.reset_part(SHEET1).unwrap();
    assert_eq!(pkg.state(SHEET1), Some(PartStateKind::Raw));
    // The part re-parses from the original bytes, without the edit.
    let sheet = pkg.xml_part(SHEET1).unwrap();
    assert!(sheet.root().attr(QName::new("", "probe")).is_none());
    assert_eq!(entries(&pkg.to_bytes().unwrap()), entries(&input));
    // Resetting a Raw part is a no-op.
    pkg.reset_part(SHEET1).unwrap();
    assert_eq!(entries(&pkg.to_bytes().unwrap()), entries(&input));
}

#[test]
fn reset_part_refusals_change_nothing() {
    let input = std::fs::read(FIXTURE).unwrap();
    let mut pkg = Package::from_bytes(input.clone()).unwrap();
    assert_matches!(pkg.reset_part("xl/missing.xml"), Err(Error::PartNotFound(_)));
    assert_eq!(pkg.to_bytes().unwrap(), input);
    pkg.set_part(SHEET1, b"<x/>".to_vec()).unwrap();
    let replaced = pkg.to_bytes().unwrap();
    assert_matches!(pkg.reset_part(SHEET1), Err(Error::Package(_)));
    assert_eq!(pkg.to_bytes().unwrap(), replaced);
}

#[test]
fn uncached_parse_reads_current_content_in_every_part_state() {
    let input = std::fs::read(FIXTURE).unwrap();
    let mut pkg = Package::from_bytes(input.clone()).unwrap();
    let check_parse = |pkg: &Package, name: &str, state| {
        let generation = pkg.generation();
        let saved = pkg.to_bytes().unwrap();
        assert_eq!(pkg.parse_part(name).unwrap().serialize().as_bytes(), pkg.read_part(name).unwrap());
        assert_eq!(pkg.state(name), Some(state));
        assert_eq!(pkg.generation(), generation);
        assert_eq!(pkg.to_bytes().unwrap(), saved);
    };

    check_parse(&pkg, SHEET1, PartStateKind::Raw);
    let cached = pkg.xml_part(SHEET1).unwrap() as *const XmlDocument;
    let parsed = pkg.parse_part(SHEET1).unwrap();
    assert_ne!(cached, &raw const parsed);
    assert_eq!(cached, pkg.parsed_part(SHEET1).unwrap() as *const XmlDocument);
    check_parse(&pkg, SHEET1, PartStateKind::Parsed { dirty: false });

    let core = "docProps/core.xml";
    let path = [
        LeafStep { ns: "http://schemas.openxmlformats.org/package/2006/metadata/core-properties", local: "coreProperties", index: 0 },
        LeafStep { ns: "http://purl.org/dc/elements/1.1/", local: "creator", index: 0 },
    ];
    pkg.xml_part_mut(core).unwrap().set_leaf_text(&path, "updated").unwrap();
    check_parse(&pkg, core, PartStateKind::Parsed { dirty: true });

    pkg.set_part(SHEET1, b"<replacement/>").unwrap();
    check_parse(&pkg, SHEET1, PartStateKind::Replaced);

    let new = pkg.add_part(PartNameRequest::Exact("xl/added.xml".into()), "application/xml",
        XmlDocument::parse(b"<added/>").unwrap()).unwrap();
    check_parse(&pkg, &new, PartStateKind::Parsed { dirty: false });

    let mut plan = RegistryPlan::new(&pkg);
    plan.stage_part(&pkg, SHEET1, XmlDocument::parse(b"<detached/>").unwrap()).unwrap();
    pkg.apply(plan).unwrap();
    check_parse(&pkg, SHEET1, PartStateKind::Parsed { dirty: false });

    assert_matches!(pkg.parse_part("absent.xml"), Err(Error::PartNotFound(_)));
}

#[test]
fn uncached_parse_applies_explicit_options_even_with_a_cached_tree() {
    const ROW: QName = QName::new(SML, "row");
    let mut pkg = Package::from_bytes(std::fs::read(FIXTURE).unwrap()).unwrap();
    pkg.xml_part(SHEET1).unwrap();
    let before = pkg.to_bytes().unwrap();
    let generation = pkg.generation();

    let options = ParseOptions::default().with_defer(&[ROW]).with_count(&[ROW]);
    let parsed = pkg.parse_part_with(SHEET1, &options).unwrap();
    assert_eq!(parsed.census(ROW), Some(2));
    assert!(parsed.root().elements().find(|child| child.name().local() == "sheetData")
        .unwrap().elements().all(|row| row.is_deferred()));
    assert_eq!(pkg.parsed_part(SHEET1).unwrap().census(ROW), None);
    assert_matches!(pkg.parse_part_with(SHEET1, &options.with_max_part_bytes(1)),
        Err(Error::PartTooLarge { limit: 1, .. }));
    assert_matches!(pkg.parse_part_with(SHEET1, &options.with_max_depth(1)),
        Err(Error::TooDeep { limit: 1, .. }));
    assert!(pkg.parse_part_with("[Content_Types].xml", &options.with_max_depth(1)).is_ok());
    assert_eq!(pkg.generation(), generation);
    assert_eq!(pkg.to_bytes().unwrap(), before);
}

#[test]
fn explicit_uncached_options_cannot_raise_package_limits() {
    let large = format!("<root>{}</root>", "x".repeat(512));
    let input = zip_of(&[
        ("[Content_Types].xml", CT_MIN),
        ("large.xml", &large),
        ("nested.xml", "<root><child/></root>"),
    ]);
    let package_options = ParseOptions::default()
        .with_max_part_bytes(512)
        .with_max_depth(1);
    let pkg = Package::from_bytes_with(input, package_options).unwrap();
    let before = pkg.to_bytes().unwrap();
    let generation = pkg.generation();
    let explicit_options = ParseOptions::default()
        .with_max_part_bytes(1024)
        .with_max_depth(4);

    assert_matches!(
        pkg.parse_part_with("large.xml", &explicit_options),
        Err(Error::PartTooLarge { limit: 512, .. })
    );
    assert_matches!(
        pkg.parse_part_with("nested.xml", &explicit_options),
        Err(Error::TooDeep { limit: 1, .. })
    );
    assert!(
        pkg.parse_part_with("[Content_Types].xml", &explicit_options)
            .is_ok()
    );
    assert!(pkg.part_names().all(|name| pkg.state(name) == Some(PartStateKind::Raw)));
    assert_eq!(pkg.generation(), generation);
    assert_eq!(pkg.to_bytes().unwrap(), before);
}

#[test]
fn release_stales_a_plan_that_edits_the_cached_registry() {
    let input = std::fs::read(FIXTURE).unwrap();
    let mut pkg = Package::from_bytes(input.clone()).unwrap();
    let registry = "[Content_Types].xml";
    pkg.xml_part(registry).unwrap();
    let mut plan = RegistryPlan::new(&pkg);
    plan.add_part(&pkg, PartNameRequest::Exact("custom/probe.xml".into()), "application/vnd.probe+xml",
        XmlDocument::parse(b"<probe/>").unwrap()).unwrap();
    let generation = pkg.generation();

    assert!(pkg.release_part(registry));
    assert_matches!(pkg.apply(plan), Err(Error::RegistryRefused { reason: RegistryRefusal::StalePlan, .. }));
    assert_eq!(pkg.generation(), generation + 1);
    assert_eq!(pkg.state(registry), Some(PartStateKind::Raw));
    assert_eq!(pkg.to_bytes().unwrap(), input);
}

#[test]
fn release_refusals_leave_current_bytes_and_generation_intact() {
    let mut pkg = Package::from_bytes(std::fs::read(FIXTURE).unwrap()).unwrap();
    let core = "docProps/core.xml";
    let path = [
        LeafStep { ns: "http://schemas.openxmlformats.org/package/2006/metadata/core-properties", local: "coreProperties", index: 0 },
        LeafStep { ns: "http://purl.org/dc/elements/1.1/", local: "creator", index: 0 },
    ];
    pkg.xml_part_mut(core).unwrap().set_leaf_text(&path, "updated").unwrap();
    pkg.set_part(SHEET1, b"<replaced/>").unwrap();
    let added = pkg.add_part(PartNameRequest::Exact("xl/nonrelease.xml".into()), "application/xml",
        XmlDocument::parse(b"<added/>").unwrap()).unwrap();
    let detached = "docProps/app.xml";
    let mut plan = RegistryPlan::new(&pkg);
    plan.stage_part(&pkg, detached, XmlDocument::parse(b"<detached/>").unwrap()).unwrap();
    pkg.apply(plan).unwrap();

    let saved = pkg.to_bytes().unwrap();
    let generation = pkg.generation();
    for name in ["absent.xml", "xl/workbook.xml", SHEET1, "docProps/app.xml", &added, detached, core] {
        assert!(!pkg.release_part(name), "{name}");
    }
    assert_eq!(pkg.generation(), generation);
    assert_eq!(pkg.to_bytes().unwrap(), saved);
}

#[test]
fn nested_relationships_keep_the_opc_depth_floor() {
    const RELS: &str = "xl/_rels/workbook.xml.rels";
    let input = std::fs::read(FIXTURE).unwrap();
    let options = ParseOptions::default().with_max_depth(1);
    let mut pkg = Package::from_bytes_with(input.clone(), options).unwrap();
    let before = pkg.to_bytes().unwrap();
    let generation = pkg.generation();
    let original_xml = decompressed(&input, RELS);
    assert_eq!(pkg.state(RELS), Some(PartStateKind::Raw));

    for read in [pkg.parse_part(RELS), pkg.parse_part_with(RELS, &options)] {
        let doc = read.unwrap();
        assert_eq!(doc.max_depth(), ooxml_core::DEFAULT_MAX_DEPTH);
        assert_eq!(doc.serialize().as_bytes(), original_xml);
    }
    assert_matches!(
        pkg.parse_part(SHEET1),
        Err(Error::TooDeep { limit: 1, .. })
    );
    assert_eq!(pkg.state(RELS), Some(PartStateKind::Raw));
    assert_eq!(pkg.generation(), generation);
    assert_eq!(pkg.to_bytes().unwrap(), before);

    let cached = pkg.xml_part(RELS).unwrap();
    assert_eq!(cached.max_depth(), ooxml_core::DEFAULT_MAX_DEPTH);
    assert_eq!(cached.serialize().as_bytes(), original_xml);
    assert_eq!(pkg.state(RELS), Some(PartStateKind::Parsed { dirty: false }));
    assert_eq!(pkg.generation(), generation);
    let mut original = entries(&input);
    let mut saved = entries(&pkg.to_bytes().unwrap());
    original.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    saved.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(saved, original);
}

#[test]
fn main_document_part_resolves_an_equivalent_stored_entry() {
    const MAIN: &str = "xl/workbook.xml";

    for (target, extra, expected) in [
        (MAIN, "", Some(MAIN)),
        ("XL/WORKBOOK.XML", "", Some(MAIN)),
        ("xl/%77orkbook.xml", "", Some(MAIN)),
        ("xl/%2577orkbook.xml", "", Some("xl/%2577orkbook.xml")),
        ("xl/absent.xml", "", Some("xl/absent.xml")),
        ("XL/WORKBOOK.XML", r#" TargetMode="External""#, None),
    ] {
        let rels = PKG_RELS.replacen(
            r#"Target="xl/workbook.xml""#,
            &format!(r#"Target="{target}"{extra}"#),
            1,
        );
        let input = zip_of(&[
            ("[Content_Types].xml", CT_MIN),
            ("_rels/.rels", &rels),
            (MAIN, "<w/>"),
        ]);
        let pkg = Package::from_bytes(input).unwrap();
        let baseline = pkg.to_bytes().unwrap();

        assert_eq!(pkg.main_document_part().as_deref(), expected, "{target}{extra}");
        assert_eq!(pkg.package_relationships().by_id("rId1").unwrap().target, target);
        assert_eq!(pkg.contains(target), target == MAIN);
        assert_eq!(pkg.read_part("_rels/.rels").unwrap(), rels.as_bytes());
        assert!(pkg.to_bytes().unwrap() == baseline, "{target}{extra}: saved bytes changed");
    }
}

fn check_save_to_long_basename(dir: &std::path::Path, existing: &std::path::Path, fresh: &std::path::Path) {
    let original = std::fs::read(FIXTURE).unwrap();
    let mut pkg = Package::open(existing).unwrap();
    let probe = QName::new("", "probe");
    pkg.xml_part_mut(SHEET1).unwrap().lens_mut::<Worksheet>().unwrap().set_attr(probe, "2").unwrap();
    let expected = pkg.to_bytes().unwrap();

    for path in [existing, fresh] {
        pkg.save(path).unwrap();
        let saved = std::fs::read(path).unwrap();
        assert!(saved == expected);
        let unaffected = |zip: &[u8]| entries(zip).into_iter().filter(|(name, ..)| name != SHEET1).collect::<Vec<_>>();
        assert_eq!(unaffected(&saved), unaffected(&original));
        let mut reopened = Package::open(path).unwrap();
        assert_eq!(reopened.xml_part(SHEET1).unwrap().root().attr(probe), Some("2"));
    }

    let names = std::fs::read_dir(dir).unwrap().map(|entry| entry.unwrap().file_name()).collect::<std::collections::BTreeSet<_>>();
    assert_eq!(names, [existing, fresh].map(|path| path.file_name().unwrap().to_owned()).into_iter().collect());
}

#[test]
fn save_uses_a_short_temporary_component_with_a_long_destination() {
    let dir = temp_dir("save-long-name");
    let mut selected = None;
    for len in (128..=255).rev() {
        let existing = dir.join(format!("{}.xlsx", "a".repeat(len - 5)));
        match std::fs::copy(FIXTURE, &existing) {
            Ok(_) => {
                let fresh = dir.join(format!("{}.xlsx", "b".repeat(len - 5)));
                selected = Some((existing, fresh));
                break;
            }
            Err(err) if err.kind() == std::io::ErrorKind::InvalidFilename => continue,
            Err(err) => panic!("could not probe an otherwise valid destination name: {err}"),
        }
    }
    if let Some((existing, fresh)) = selected {
        check_save_to_long_basename(&dir, &existing, &fresh);

        // The same long name already succeeded as a file and is reused as
        // a nonempty directory to exercise cleanup after the rename fails.
        std::fs::remove_file(&fresh).unwrap();
        std::fs::create_dir(&fresh).unwrap();
        let sentinel = fresh.join("keep.txt");
        std::fs::write(&sentinel, b"keep this").unwrap();
        let pkg = Package::open(&existing).unwrap();
        assert_matches!(pkg.save(&fresh), Err(Error::Io(_)));
        assert_eq!(std::fs::read(&sentinel).unwrap(), b"keep this");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(unix)]
#[test]
fn save_accepts_a_long_non_utf8_destination_name() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt as _;

    let dir = temp_dir("save-non-utf8-name");
    // Some Unix filesystems only accept UTF-8 names. Test actual support in
    // this directory before trying the long name.
    let short = dir.join(OsString::from_vec(vec![0xff]));
    if std::fs::write(&short, []).is_err() {
        std::fs::remove_dir_all(dir).unwrap();
        return;
    }
    std::fs::remove_file(short).unwrap();

    let destination = |byte| {
        let mut name = vec![0xff; 244];
        name.push(byte);
        name.extend_from_slice(b".xlsx");
        dir.join(OsString::from_vec(name))
    };
    let existing = destination(b'a');
    let fresh = destination(b'b');
    match std::fs::copy(FIXTURE, &existing) {
        Ok(_) => check_save_to_long_basename(&dir, &existing, &fresh),
        Err(err) if err.kind() == std::io::ErrorKind::InvalidFilename => (),
        Err(err) => panic!("could not probe an otherwise valid non-UTF-8 destination name: {err}"),
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn concurrent_saves_leave_complete_packages_without_temporary_siblings() {
    let dir = temp_dir("save-concurrent");
    let probe = QName::new("", "probe");
    let shared = dir.join("shared.xlsx");
    let barrier = std::sync::Barrier::new(8);
    let input = std::fs::read(FIXTURE).unwrap();

    std::thread::scope(|scope| {
        for i in 0..8 {
            let distinct = dir.join(format!("distinct-{i}.xlsx"));
            let shared = &shared;
            let barrier = &barrier;
            let input = &input;
            scope.spawn(move || {
                let mut pkg = Package::from_bytes(input.clone()).unwrap();
                let value = format!("{i}");
                pkg.xml_part_mut(SHEET1).unwrap().lens_mut::<Worksheet>().unwrap().set_attr(probe, &value).unwrap();
                barrier.wait();
                pkg.save(distinct).unwrap();
                if i < 4 {
                    pkg.save(shared).unwrap();
                }
            });
        }
    });
    for i in 0..8 {
        let path = dir.join(format!("distinct-{i}.xlsx"));
        let mut saved = Package::open(path).unwrap();
        let expected = format!("{i}");
        assert_eq!(saved.xml_part(SHEET1).unwrap().root().attr(probe), Some(expected.as_str()));
    }
    let mut saved = Package::open(&shared).unwrap();
    assert_matches!(saved.xml_part(SHEET1).unwrap().root().attr(probe), Some("0" | "1" | "2" | "3"));
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 9);
    std::fs::remove_dir_all(dir).unwrap();
}
