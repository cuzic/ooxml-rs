use ooxml_core::schema::__private::Sealed;
use ooxml_core::{
    AttrSpec, ChildOf, Content, DetachRefusal, Detachable, ElementSpec, Error, QName,
    SamePartOptions, SameType, Slot, XmlDocument,
};

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const W14: &str = "http://schemas.microsoft.com/office/word/2010/wordml";
const RPR: QName = QName::new(W, "rPr");

const REQUIRED: [QName; 8] = [
    QName::new(W, "ins"),
    QName::new(W, "del"),
    QName::new(W, "moveFrom"),
    QName::new(W, "moveTo"),
    QName::new(W14, "conflictIns"),
    QName::new(W14, "conflictDel"),
    QName::new(W, "oMath"),
    QName::new(W, "rPrChange"),
];

enum Container {}
enum Mark {}
enum Run {}

impl ElementSpec for Container {
    const QNAME: QName = QName::new(W, "container");
    const SDK_NAME: &'static str = "test:container";
    const ATTRS: &'static [AttrSpec] = &[];
    const CONTENT: Content = Content::Slots(&[Slot {
        names: &[RPR],
        wildcard: None,
        max_each: None,
        max_total: None,
    }]);
}
impl ElementSpec for Mark {
    const QNAME: QName = RPR;
    const SDK_NAME: &'static str = "w:CT_ParaRPr/w:rPr";
    const ATTRS: &'static [AttrSpec] = &[];
    const CONTENT: Content = Content::Empty;
}
impl ElementSpec for Run {
    const QNAME: QName = RPR;
    const SDK_NAME: &'static str = "w:CT_RPr/w:rPr";
    const ATTRS: &'static [AttrSpec] = &[];
    const CONTENT: Content = Content::Empty;
}
impl Sealed for Mark {}
impl Sealed for Run {}
impl Detachable for Mark {
    const UNIQUE_ATTRS: &'static [ooxml_core::UniqueAttr] = &[];
}
impl Detachable for Run {
    const UNIQUE_ATTRS: &'static [ooxml_core::UniqueAttr] = &[];
}
impl ChildOf<Container> for Mark {}
impl ChildOf<Container> for Run {}

impl SameType<Mark> for Run {
    const REQUIRED_SKIP: &'static [QName] = &REQUIRED;
}

fn document() -> (String, XmlDocument) {
    let xml = format!(
        r#"<w:container xmlns:w="{W}" xmlns:w14="{W14}"><w:rPr><w:ins/><w:del/><w:moveFrom/><w:moveTo/><w14:conflictIns/><w14:conflictDel/><w:oMath/><w:rPrChange/><w:b/></w:rPr></w:container>"#
    );
    let doc = XmlDocument::parse(xml.as_bytes()).unwrap();
    (xml, doc)
}

#[test]
fn every_missing_required_name_refuses_both_detach_modes_without_changing_xml() {
    let (xml, doc) = document();
    let container = doc.lens::<Container>().unwrap();
    let mark = container.child::<Mark>().unwrap();
    let opts = SamePartOptions::default();
    for required in REQUIRED {
        let skips = REQUIRED
            .into_iter()
            .filter(|name| *name != required)
            .collect::<Vec<_>>();
        std::assert_matches!(
            mark.detach_as::<Run>(&skips),
            Err(Error::NotDetachable { reason: DetachRefusal::RequiredSkipMissing, name })
                if name == required.to_string()
        );
        std::assert_matches!(
            mark.detach_same_part_as::<Run>(&skips, &opts),
            Err(Error::NotDetachable { reason: DetachRefusal::RequiredSkipMissing, name })
                if name == required.to_string()
        );
        assert_eq!(doc.serialize(), xml);
    }
}

#[test]
fn complete_skip_list_can_copy_only_the_kept_formatting() {
    let (_, mut doc) = document();
    let container = doc.lens::<Container>().unwrap();
    let mark = container.child::<Mark>().unwrap();
    let copies = mark.detach_as::<Run>(&REQUIRED).unwrap();
    doc.lens_mut::<Container>()
        .unwrap()
        .insert_detached(&copies)
        .unwrap();
    let root = doc.root();
    let out = root.elements().nth(1).unwrap();
    let children = out.elements().collect::<Vec<_>>();
    assert_eq!(children.len(), 1);
    assert!(children[0].is(QName::new(W, "b")));
}

#[test]
fn an_unfiltered_move_cannot_use_a_required_skip_pair() {
    let (xml, mut doc) = document();
    let source = doc
        .lens::<Container>()
        .unwrap()
        .child::<Run>()
        .unwrap()
        .move_source();
    let mut parent = doc.lens_mut::<Container>().unwrap();
    std::assert_matches!(
        parent.check_move_in_by::<Mark>(&source, |_, _| panic!("no move should be planned")),
        Err(Error::NotDetachable {
            reason: DetachRefusal::RequiredSkipMissing,
            ..
        })
    );
    std::assert_matches!(
        parent.move_in_by::<Mark>(&source, |_, _| panic!("no move should be planned")),
        Err(Error::NotDetachable {
            reason: DetachRefusal::RequiredSkipMissing,
            ..
        })
    );
    std::assert_matches!(
        parent.move_in::<Mark>(&source),
        Err(Error::NotDetachable {
            reason: DetachRefusal::RequiredSkipMissing,
            ..
        })
    );
    assert_eq!(doc.serialize(), xml);
}
