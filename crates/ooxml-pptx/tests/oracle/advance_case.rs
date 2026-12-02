use ooxml_pptx::{Advance, Presentation};

pub struct Case {
    pub name: &'static str,
    pub fixture: &'static str,
    pub slide: usize,
    pub part: &'static str,
    pub click: bool,
    pub delay: Option<u32>,
    pub count: usize,
    pub inserted: bool,
}

impl Case {
    pub fn edit(&self, deck: &mut Presentation) -> ooxml_pptx::Result<()> {
        deck.slide_mut(self.slide)?.set_advance(Advance {
            on_click: self.click,
            after_ms: self.delay,
        })
    }
}

pub const CASES: &[Case] = &[
    Case {
        name: "advance-direct",
        fixture: "project/powerpoint-legacy-deck-comment.pptx",
        slide: 0,
        part: "ppt/slides/slide1.xml",
        click: false,
        delay: Some(1250),
        count: 1,
        inserted: false,
    },
    Case {
        name: "advance-wrapped",
        fixture: "poi/bug68703.pptx",
        slide: 0,
        part: "ppt/slides/slide1.xml",
        click: false,
        delay: Some(1250),
        count: 2,
        inserted: false,
    },
    Case {
        name: "advance-branch-effects",
        fixture: "libreoffice/airplane-transition.pptx",
        slide: 0,
        part: "ppt/slides/slide2.xml",
        click: true,
        delay: Some(450),
        count: 2,
        inserted: false,
    },
    Case {
        name: "advance-legacy-choice",
        fixture: "open-xml-sdk/animation.pptx",
        slide: 1,
        part: "ppt/slides/slide2.xml",
        click: false,
        delay: Some(1250),
        count: 2,
        inserted: false,
    },
    Case {
        name: "advance-insert",
        fixture: "open-xml-sdk/animation.pptx",
        slide: 0,
        part: "ppt/slides/slide1.xml",
        click: false,
        delay: Some(1250),
        count: 1,
        inserted: true,
    },
    Case {
        name: "advance-zero",
        fixture: "project/powerpoint-legacy-deck-comment.pptx",
        slide: 0,
        part: "ppt/slides/slide1.xml",
        click: false,
        delay: Some(0),
        count: 1,
        inserted: false,
    },
    Case {
        name: "advance-click-only",
        fixture: "project/powerpoint-legacy-deck-comment.pptx",
        slide: 0,
        part: "ppt/slides/slide1.xml",
        click: true,
        delay: None,
        count: 1,
        inserted: false,
    },
];
