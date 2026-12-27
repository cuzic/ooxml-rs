//! Per-save ZIP compression choice (ADR-0037 §6): a deck built by
//! `Presentation::new()` uses the requested method for every part, while
//! a loaded deck keeps the input's method and bytes for untouched parts.

use std::io::{Cursor, Read};
use std::time::{Duration, UNIX_EPOCH};

use ooxml_pptx::{NewOptions, Presentation};

const FIX: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../reference/fixtures/pptx");

fn fixed() -> NewOptions {
    NewOptions { created: UNIX_EPOCH + Duration::from_secs(1_794_822_645), ..NewOptions::default() }
}

/// (name, compression method, CRC-32, compressed bytes) per entry.
fn entries(bytes: &[u8]) -> Vec<(String, zip::CompressionMethod, u32, Vec<u8>)> {
    let mut ar = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    (0..ar.len())
        .map(|i| {
            let mut f = ar.by_index_raw(i).unwrap();
            let mut raw = Vec::new();
            f.read_to_end(&mut raw).unwrap();
            (f.name().unwrap().into_owned(), f.compression(), f.crc32(), raw)
        })
        .collect()
}

fn blank(p: &mut Presentation) -> ooxml_pptx::LayoutRef {
    let layouts = p.layouts().unwrap();
    layouts.iter().find(|l| l.layout_type.as_deref() == Some("blank")).unwrap_or(&layouts[0]).clone()
}

#[test]
fn new_deck_uses_the_requested_method_for_every_part() {
    for compressed in [false, true] {
        let mut p = Presentation::new_with(fixed()).unwrap();
        let layout = blank(&mut p);
        p.add_slide(&layout, None).unwrap();
        let out = p.to_bytes_with_compression(compressed).unwrap();
        let want = if compressed { zip::CompressionMethod::Deflated } else { zip::CompressionMethod::Stored };
        let all = entries(&out);
        assert!(!all.is_empty());
        for (name, method, ..) in &all {
            if name.ends_with('/') {
                continue;
            }
            assert_eq!(*method, want, "{name} (compressed={compressed})");
        }
        let q = Presentation::from_bytes(out).unwrap();
        assert_eq!(q.slide_count(), 1);
    }
}

#[test]
fn loaded_deck_keeps_untouched_parts_verbatim() {
    let input = std::fs::read(format!("{FIX}/poi/shapes.pptx")).unwrap();
    // the fixture mixes methods: slides and the theme deflated, media stored
    let all = entries(&input);
    assert!(all.iter().any(|(_, m, _, _)| *m == zip::CompressionMethod::Stored));
    assert!(all.iter().any(|(_, m, _, _)| *m == zip::CompressionMethod::Deflated));
    for compressed in [false, true] {
        let mut p = Presentation::from_bytes(input.clone()).unwrap();
        let count = p.slide_count();
        assert!(count > 1);
        let layout = blank(&mut p);
        p.add_slide(&layout, None).unwrap();
        let new_slide = p.slides().last().unwrap().unwrap().part_name.clone();
        let out = p.to_bytes_with_compression(compressed).unwrap();
        let want = if compressed { zip::CompressionMethod::Deflated } else { zip::CompressionMethod::Stored };
        let (before, after) = (entries(&input), entries(&out));
        // `add_slide` rewrites the registries; the slide and its rels are new
        let rewritten = ["ppt/presentation.xml", "ppt/_rels/presentation.xml.rels", "[Content_Types].xml", "docProps/app.xml"];
        for name in rewritten {
            assert!(before.iter().any(|e| e.0 == name), "{name} missing from the fixture");
        }
        for updated in &after {
            let original = before.iter().find(|e| e.0 == updated.0);
            match original {
                None => {
                    // a new part (the slide, its rels): requested method
                    assert!(!updated.0.ends_with('/'), "new directory {}", updated.0);
                    assert_eq!(updated.1, want, "{} (compressed={compressed})", updated.0);
                }
                Some(original) if rewritten.contains(&updated.0.as_str()) || updated.0 == new_slide => {
                    assert_eq!(updated.1, want, "{} (compressed={compressed})", updated.0);
                    assert_ne!(updated.3, original.3, "{} was not rewritten", updated.0);
                }
                Some(original) => {
                    assert_eq!(updated, original, "{} changed (compressed={compressed})", updated.0);
                }
            }
        }
        // the untouched set really holds other slides, the theme and media
        let untouched: Vec<&str> = after
            .iter()
            .filter(|e| before.iter().any(|o| o.0 == e.0) && !rewritten.contains(&e.0.as_str()) && e.0 != new_slide)
            .map(|e| e.0.as_str())
            .collect();
        assert!(untouched.contains(&"ppt/theme/theme1.xml"), "theme rewritten: {untouched:?}");
        assert!(untouched.iter().any(|n| n.starts_with("ppt/media/")), "media rewritten: {untouched:?}");
        assert!(untouched.iter().any(|n| n.starts_with("ppt/slides/slide")), "all slides rewritten: {untouched:?}");
        // each original method survives in both modes
        let by_name = |name: &str| after.iter().find(|e| e.0 == name).unwrap();
        assert_eq!(by_name("ppt/media/image1.jpg").1, zip::CompressionMethod::Stored);
        assert_eq!(by_name("ppt/slides/slide1.xml").1, zip::CompressionMethod::Deflated);
        let q = Presentation::from_bytes(out).unwrap();
        assert_eq!(q.slide_count(), count + 1);
    }
}

#[test]
fn save_with_compression_matches_to_bytes_and_leaves_no_temporary() {
    let dir = std::env::temp_dir().join(format!("ooxml-pptx-test-save-compression-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("deck.pptx");
    let mut p = Presentation::new_with(fixed()).unwrap();
    let layout = blank(&mut p);
    p.add_slide(&layout, None).unwrap();
    p.save_with_compression(&path, false).unwrap();
    let expected = p.to_bytes_with_compression(false).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), expected);
    // saving over the same path is safe, like `save`
    p.save_with_compression(&path, true).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), p.to_bytes_with_compression(true).unwrap());
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    Presentation::open(&path).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
}
