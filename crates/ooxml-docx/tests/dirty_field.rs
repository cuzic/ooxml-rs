mod common;

use ooxml_docx::{Document, Error, FieldSpec, RunPosition};
use std::assert_matches;

#[test]
fn dirty_field_refusals_preserve_bytes() {
    let refuse = |body, settings, spec| {
        let source = common::docx(body, Some(settings), None);
        let mut doc = Document::from_bytes(source.clone()).unwrap();
        let p = doc.paragraph(0).unwrap();
        let at = match p.run(0) {
            Some(run) => RunPosition::After(run.run_ref()),
            None => RunPosition::EndOf(p.para_ref()),
        };
        let err = doc.insert_dirty_field(at, spec).unwrap_err();
        assert_eq!(doc.to_bytes().unwrap(), source);
        err
    };
    let toc = || FieldSpec::Toc { levels: (1, 3), hyperlinks: false };
    assert_matches!(refuse("<w:p/>", "<w:trackRevisions/>", toc()), Error::TrackRevisionsOn);
    assert_matches!(
        refuse("<w:p/>", "<w:documentProtection w:edit='readOnly' w:enforcement='1'/>", toc()),
        Error::DocumentProtected { .. }
    );
    assert_matches!(
        refuse("<w:p><w:fldSimple w:instr=' TOC '/></w:p>", "", toc()),
        Error::StaleFieldRisk { .. }
    );
    assert_matches!(
        refuse("<w:p/>", "", FieldSpec::Page),
        Error::InvalidValue { what: "dirty field", .. }
    );
    assert_matches!(
        refuse("<w:p/>", "", FieldSpec::PageRef { bookmark: "Missing".into(), hyperlink: false }),
        Error::UnknownBookmark { .. }
    );
    assert_matches!(
        refuse(
            "<w:p><w:r><w:fldChar w:fldCharType='begin'/></w:r><w:r><w:instrText> PAGE </w:instrText></w:r><w:r><w:fldChar w:fldCharType='end'/></w:r></w:p>",
            "",
            toc(),
        ),
        Error::InsideField
    );
}
