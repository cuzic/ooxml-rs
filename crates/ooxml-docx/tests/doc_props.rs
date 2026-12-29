use ooxml_docx::Document;

#[test]
fn normalized_blank_properties() {
    let blank = include_bytes!("../../../spikes/0038-docxjs/blank-base/blank.docx");
    let mut doc = Document::from_bytes(blank.as_slice()).unwrap();
    doc.write_gate().unwrap();
    doc.set_core_text_property("title", "Blank").unwrap();
    doc.set_app_text_property("company", "Example").unwrap();
    let doc = Document::from_bytes(doc.to_bytes().unwrap()).unwrap();
    assert_eq!(doc.core_text_property("title").unwrap().as_deref(), Some("Blank"));
    assert_eq!(doc.app_text_property("company").unwrap().as_deref(), Some("Example"));
}
