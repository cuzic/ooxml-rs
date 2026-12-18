//! ADR-0019 §11.6. Run with COMMENT_CORPUS pointing to the pinned corpus roots
//! (as a path list). Committed fixtures are always included.
//! Set COMMENT_CORPUS_ORACLE_DIR to retain the successful input/output
//! pairs for `tests/oracle/comments.py --sweep DIR`.
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use ooxml_core::{EnumValue, Package, opc::rels_part_name};
use ooxml_pptx::{
    Anchor, AuthorIdentity, CommentAnchor, CommentAuthor, CommentId, Error, NewComment,
    Presentation, ShapeKind,
};
use sha2::{Digest, Sha256};

const MODERN: &str = "http://schemas.microsoft.com/office/2018/10/relationships/comments";
const AUTHORS: &str = "http://schemas.microsoft.com/office/2018/10/relationships/authors";
const LEGACY: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments";

fn collect(path: &Path, files: &mut Vec<PathBuf>) {
    for item in std::fs::read_dir(path).unwrap() {
        let item = item.unwrap();
        let kind = item.file_type().unwrap();
        if kind.is_dir() {
            collect(&item.path(), files);
        } else if kind.is_file()
            && item
                .path()
                .extension()
                .is_some_and(|v| v.eq_ignore_ascii_case("pptx"))
        {
            files.push(item.path());
        }
    }
}

fn new_comment() -> NewComment {
    NewComment {
        author: CommentAuthor {
            name: "Corpus Author".into(),
            identity: AuthorIdentity::Local,
            initials: None,
        },
        text: "Corpus comment".into(),
        created: Some(std::time::UNIX_EPOCH),
        lang: None,
    }
}

fn variant(error: &Error) -> &str {
    match error {
        Error::ShapeNotFound => "ShapeNotFound",
        Error::UnsupportedContent(_) => "UnsupportedContent",
        Error::CreationIdsExhausted => "CreationIdsExhausted",
        Error::CommentPartNotEditable { .. } => "CommentPartNotEditable",
        Error::AuthorsPartNotEditable { .. } => "AuthorsPartNotEditable",
        _ => "Unexpected",
    }
}

fn check_locality(input_bytes: Vec<u8>, output_bytes: &[u8], output: &Package, slide: &str) {
    let input = Package::from_bytes(input_bytes.clone()).unwrap();
    let main = output.main_document_part().unwrap();
    let slide_rels = output.relationships(slide).unwrap();
    let comments = slide_rels
        .resolve(slide_rels.by_type(MODERN).next().unwrap())
        .unwrap();
    let main_rels = output.relationships(&main).unwrap();
    let authors = main_rels
        .resolve(main_rels.by_type(AUTHORS).next().unwrap())
        .unwrap();
    let mut allowed = vec![comments.as_str(), authors.as_str(), "[Content_Types].xml"];
    let slide_rels_part = rels_part_name(Some(slide));
    let main_rels_part = rels_part_name(Some(&main));
    if !input.contains(&comments) {
        allowed.extend([slide, &slide_rels_part]);
    }
    if !input.contains(&authors) {
        allowed.push(&main_rels_part);
    }
    compare_parts(&input_bytes, output_bytes, &allowed);
}

fn compare_parts(before: &[u8], after: &[u8], allowed: &[&str]) {
    let mut input_zip = zip::ZipArchive::new(std::io::Cursor::new(before)).unwrap();
    let mut output_zip = zip::ZipArchive::new(std::io::Cursor::new(after)).unwrap();
    let input_parts: BTreeSet<_> = input_zip
        .file_names()
        .map(|name| name.unwrap().into_owned())
        .collect();
    let output_parts: BTreeSet<_> = output_zip
        .file_names()
        .map(|name| name.unwrap().into_owned())
        .collect();
    for part in input_parts
        .difference(&output_parts)
        .chain(output_parts.difference(&input_parts))
    {
        assert!(
            allowed.contains(&part.as_str()),
            "unexpected added or removed part {part}"
        );
    }
    for part in input_parts
        .intersection(&output_parts)
        .filter(|part| !allowed.contains(&part.as_str()))
    {
        // The sweep includes packages whose untouched entries have bad CRCs.
        // ZIP raw readers compare what the lossless writer passes through.
        let mut original = input_zip.get_raw_by_raw_name(part.as_bytes()).unwrap();
        let mut saved = output_zip.get_raw_by_raw_name(part.as_bytes()).unwrap();
        assert_eq!(original.crc32(), saved.crc32(), "{part}");
        let mut original_bytes = Vec::new();
        let mut saved_bytes = Vec::new();
        std::io::Read::read_to_end(&mut original, &mut original_bytes).unwrap();
        std::io::Read::read_to_end(&mut saved, &mut saved_bytes).unwrap();
        assert_eq!(original_bytes, saved_bytes, "changed {part}");
    }
}

fn check_lifecycle(
    mut deck: Presentation,
    mut before: Vec<u8>,
    source: &str,
    id: &CommentId,
    label: &str,
) {
    use ooxml_schema::pml::CommentStatus;

    let rels = deck.package().relationships(source).unwrap();
    let part = rels.resolve(rels.by_type(MODERN).next().unwrap()).unwrap();
    let slide_rels = rels_part_name(Some(source));
    let mut reply = None;
    for operation in [
        "reply",
        "edit",
        "resolve",
        "unresolve",
        "delete-reply",
        "delete-thread",
    ] {
        let result = match operation {
            "reply" => deck
                .reply_to_comment(0, id, new_comment())
                .map(|reply_id| reply = Some(reply_id)),
            "edit" => deck.set_comment_text(0, reply.as_ref().unwrap(), "Edited\r\nreply\u{b}more"),
            "resolve" => deck.set_comment_resolved(0, id, true),
            "unresolve" => deck.set_comment_resolved(0, id, false),
            "delete-reply" => deck.delete_comment(0, reply.as_ref().unwrap()),
            "delete-thread" => deck.delete_comment(0, id),
            _ => unreachable!(),
        };
        let saved = deck.to_bytes().unwrap();
        if let Err(error) = result {
            assert_eq!(
                before, saved,
                "{label} {operation} changed the package on refusal"
            );
            panic!("{label} {operation} unexpectedly refused: {error}");
        }
        if operation == "delete-thread" && !deck.package().contains(&part) {
            compare_parts(
                &before,
                &saved,
                &[&part, source, &slide_rels, "[Content_Types].xml"],
            );
        } else {
            compare_parts(&before, &saved, &[&part]);
        }

        let mut reopened = Presentation::from_bytes(saved.clone()).unwrap();
        let view = reopened.deck().unwrap();
        let slide = view.slide(0).unwrap();
        let comments = slide.comments().unwrap();
        let thread = comments.iter().find(|entry| entry.id == Some(id.as_str()));
        if operation == "delete-thread" {
            assert!(thread.is_none());
        } else {
            let thread = thread.unwrap();
            if operation == "resolve" {
                assert_eq!(
                    thread.status,
                    Some(EnumValue::Known(CommentStatus::Resolved))
                );
            } else {
                assert!(thread.status.is_none());
            }
            if operation == "delete-reply" {
                assert!(thread.replies.is_empty());
            } else {
                let [stored] = thread.replies.as_slice() else {
                    panic!("{label}: wrong number of replies")
                };
                assert_eq!(stored.id, reply.as_ref().map(CommentId::as_str));
                assert_eq!(stored.author.as_ref().unwrap().name, "Corpus Author");
                assert_eq!(
                    stored.text,
                    if operation == "reply" {
                        "Corpus comment"
                    } else {
                        "Edited\nreply\u{b}more"
                    }
                );
            }
        }
        before = saved;
    }
}

#[test]
#[ignore = "requires the external pinned ADR-0019 corpora"]
fn comment_lifecycle_on_corpus() {
    let roots = std::env::var_os("COMMENT_CORPUS").expect("set COMMENT_CORPUS");
    let artifacts = std::env::var_os("COMMENT_CORPUS_ORACLE_DIR").map(PathBuf::from);
    if let Some(dir) = &artifacts {
        std::fs::create_dir_all(dir).unwrap();
    }
    let mut cases = Vec::new();
    let mut files = Vec::new();
    for root in std::env::split_paths(&roots)
        .chain([Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference/fixtures/pptx")])
    {
        collect(&root, &mut files);
    }
    files.sort();
    let allowlist: BTreeSet<_> = include_str!("data/comment_sweep_allowlist.txt")
        .lines()
        .map(|line| line.split('#').next().unwrap().trim())
        .filter(|line| !line.is_empty())
        .collect();
    let mut actual = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let (mut unopened, mut unavailable, mut legacy, mut added) = (0, 0, 0, 0);
    for path in files {
        let bytes = std::fs::read(&path).unwrap();
        let hash: String = Sha256::digest(&bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        if !seen.insert(hash.clone()) {
            continue;
        }
        let mut presentation = match Presentation::from_bytes(bytes) {
            Ok(deck) => deck,
            Err(error) => {
                unopened += 1;
                eprintln!(
                    "open skip {hash} {}: {error}",
                    path.file_name().unwrap().display()
                );
                continue;
            }
        };
        if presentation.slide_count() == 0 {
            unavailable += 1;
            continue;
        }
        let pkg = presentation.package();
        if pkg.part_names().any(|part| {
            pkg.relationships(part)
                .is_ok_and(|rels| rels.by_type(LEGACY).next().is_some())
        }) {
            legacy += 1;
            continue;
        }
        let shape = match presentation.slide(0) {
            Ok(slide) => slide
                .shapes()
                .into_iter()
                .find(|shape| shape.depth() == 0 && *shape.kind() == ShapeKind::Shape)
                .map(|shape| shape.id())
                .transpose(),
            Err(error) => {
                unavailable += 1;
                eprintln!(
                    "slide skip {hash} {}: {error}",
                    path.file_name().unwrap().display()
                );
                continue;
            }
        };
        for (step, anchor) in [
            ("slide", Ok(CommentAnchor::Slide)),
            (
                "shape",
                shape.and_then(|id| id.map(CommentAnchor::Shape).ok_or(Error::ShapeNotFound)),
            ),
        ] {
            let before = presentation.to_bytes().unwrap();
            let expected = anchor.as_ref().ok().map(|anchor| match anchor {
                CommentAnchor::Slide => Anchor::Slide,
                CommentAnchor::Shape(id) => Anchor::Shapes(vec![*id]),
            });
            let result =
                anchor.and_then(|anchor| presentation.add_comment(0, anchor, new_comment()));
            match result {
                Ok(id) => {
                    let saved = presentation.to_bytes().unwrap();
                    let mut reopened = Presentation::from_bytes(saved.clone()).unwrap();
                    let view = reopened.deck().unwrap();
                    let slide = view.slide(0).unwrap();
                    let comments = slide.comments().unwrap();
                    let entry = comments
                        .iter()
                        .find(|entry| entry.id == Some(id.as_str()))
                        .unwrap();
                    assert_eq!(Some(&entry.anchor), expected.as_ref());
                    assert_eq!(entry.text, "Corpus comment");
                    assert_eq!(entry.author.as_ref().unwrap().name, "Corpus Author");
                    let source = presentation.slide(0).unwrap().info().part_name.clone();
                    if let Some(dir) = &artifacts {
                        let case = format!("{hash}-{step}");
                        std::fs::write(dir.join(format!("{case}.input.pptx")), &before).unwrap();
                        std::fs::write(dir.join(format!("{case}.pptx")), &saved).unwrap();
                        cases.push((case, source.clone()));
                    }
                    check_locality(before, &saved, reopened.package(), &source);
                    check_lifecycle(reopened, saved, &source, &id, &format!("{hash}-{step}"));
                    added += 1;
                }
                Err(error) => {
                    assert_eq!(
                        before,
                        presentation.to_bytes().unwrap(),
                        "{hash} {step}: {error}"
                    );
                    let key = format!("{hash} {step} {}", variant(&error));
                    eprintln!(
                        "refusal {key} # {}: {error}",
                        path.file_name().unwrap().display()
                    );
                    actual.insert(key);
                }
            }
        }
    }
    if let Some(dir) = &artifacts {
        std::fs::write(dir.join("sweep.json"), serde_json::to_vec(&cases).unwrap()).unwrap();
    }
    let actual: BTreeSet<_> = actual.iter().map(String::as_str).collect();
    let extra: Vec<_> = actual.difference(&allowlist).collect();
    let stale: Vec<_> = allowlist.difference(&actual).collect();
    println!(
        "{} distinct packages; {unopened} open skips; {unavailable} no readable first slide; {legacy} legacy skips; {added} adds and {} subsequent lifecycle operations; {} refusals; {} unallowlisted; {} stale",
        seen.len(),
        added * 6,
        actual.len(),
        extra.len(),
        stale.len()
    );
    assert!(
        extra.is_empty() && stale.is_empty(),
        "unallowlisted: {extra:?}; stale: {stale:?}"
    );
}
