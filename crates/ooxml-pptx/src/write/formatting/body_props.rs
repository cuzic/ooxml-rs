//! Text-body properties (G4, ADR-0016 §5): the `a:bodyPr` attributes and
//! the autofit choice of a shape's `p:txBody`.
//!
//! Every setter takes `None` for "remove the direct value so the body
//! inherits it again" (ADR-0016 principle 2), stages the edit on a clone
//! (a refusal leaves the package byte-identical), and changes no byte when
//! the value already matches (principle 4). Table-cell bodies (`a:txBody`,
//! whose margins and anchoring live on `a:tcPr`) and other non-shape
//! bodies are refused with [`Error::UnsupportedContent`].

use super::autofit::AUTOFIT;
use super::*;
use dml::{
    BodyProperties, NoAutoFit, NormalAutoFit, NormalAutoFitViewMut, ShapeAutoFit,
    TextAnchoringTypeValues, TextVerticalValues, TextWrappingValues,
};

/// Inner text margins in EMU. Each `None` field removes that inset so the
/// body inherits it again.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Insets {
    /// `a:bodyPr@lIns`.
    pub left: Option<i32>,
    /// `a:bodyPr@tIns`.
    pub top: Option<i32>,
    /// `a:bodyPr@rIns`.
    pub right: Option<i32>,
    /// `a:bodyPr@bIns`.
    pub bottom: Option<i32>,
}

impl Insets {
    fn validate(&self) -> Result<()> {
        for (value, what) in [
            (self.left, "lIns"),
            (self.top, "tIns"),
            (self.right, "rIns"),
            (self.bottom, "bIns"),
        ] {
            if let Some(value) = value {
                check_range(value, 0, i32::MAX, what)?;
            }
        }
        Ok(())
    }
}

/// The explicit autofit choice for a text body, with the cached normal
/// scale. (Named `*Spec` like the other write values because [`Autofit`]
/// is the Phase 1 read type.)
///
/// [`Autofit`]: crate::Autofit
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AutofitSpec {
    /// `a:noAutofit`: disable autofit.
    None,
    /// `a:normAutofit`: scale text to fit the shape. Both scales are
    /// thousandths of a percent; `None` leaves the attribute unwritten.
    Normal {
        /// `@fontScale` (`ST_TextFontScalePercent`: 1000..=100000).
        font_scale: Option<i32>,
        /// `@lnSpcReduction` (`ST_TextSpacingPercent`: 0..=13200000).
        line_space_reduction: Option<i32>,
    },
    /// `a:spAutoFit`: resize the shape to fit the text.
    Shape,
}

impl AutofitSpec {
    fn validate(&self) -> Result<()> {
        if let Self::Normal { font_scale, line_space_reduction } = self {
            if let Some(value) = font_scale {
                check_range(*value, 1000, 100_000, "fontScale")?;
            }
            if let Some(value) = line_space_reduction {
                check_range(*value, 0, 13_200_000, "lnSpcReduction")?;
            }
        }
        Ok(())
    }
}

fn scale_matches(node: &RawNode, attr: QName, value: Option<i32>) -> bool {
    match (node.attr(attr).and_then(parse_dml_percent), value) {
        (None, None) => true,
        (Some(old), Some(want)) => old.percent() == DmlPercent::Thousandths(want).percent(),
        _ => false,
    }
}

fn autofit_matches(node: Option<&RawNode>, autofit: &AutofitSpec) -> bool {
    let current = only_choice(node, &AUTOFIT);
    match autofit {
        AutofitSpec::None => current.is_some_and(|child| child.is(NoAutoFit::QNAME)),
        AutofitSpec::Shape => current.is_some_and(|child| child.is(ShapeAutoFit::QNAME)),
        AutofitSpec::Normal { font_scale, line_space_reduction } => current.is_some_and(|child| {
            child.is(NormalAutoFit::QNAME)
                && scale_matches(child, NormalAutoFit::ATTR_FONT_SCALE, *font_scale)
                && scale_matches(child, NormalAutoFit::ATTR_LN_SPC_REDUCTION, *line_space_reduction)
        }),
    }
}

fn autofit_present(node: Option<&RawNode>) -> bool {
    node.is_some_and(|node| {
        node.elements().any(|child| {
            AUTOFIT.iter().any(|&name| child.is(name))
        })
    })
}

fn attr_present(node: Option<&RawNode>, attr: QName) -> bool {
    node.and_then(|node| node.attr(attr)).is_some()
}

impl TextBodyMut<'_> {
    /// This body's `a:bodyPr` child, if any, after the shape-only and
    /// well-formedness checks shared by every body-property setter.
    fn shape_body_props(&self) -> Result<Option<&RawNode>> {
        let node = self.node();
        if !node.is(pml::TextBody::QNAME) {
            return Err(Error::UnsupportedContent(format!(
                "body properties of {} (only the p:txBody of a p:sp is supported)",
                node.name().display()
            )));
        }
        body_paragraphs(node)?;
        checked_properties(node, BodyProperties::QNAME)
    }

    /// Sets the vertical text direction (`a:bodyPr@vert`); `None` removes
    /// it so the body inherits it again.
    pub fn set_vertical(&mut self, vertical: Option<TextVerticalValues>) -> Result<()> {
        let props = self.shape_body_props()?;
        let changed = match vertical {
            Some(value) => !attr_equals(
                props,
                BodyProperties::ATTR_VERT,
                &FormatChange::Set(value),
                enum_value,
            ),
            None => attr_present(props, BodyProperties::ATTR_VERT),
        };
        if !changed {
            return Ok(());
        }
        let mut staged = self.doc.clone();
        let body = body_lens(&mut staged, &self.path)?;
        with_body!(body, lens => apply_vertical(lens, vertical))?;
        *self.doc = staged;
        Ok(())
    }

    /// Sets text wrapping (`a:bodyPr@wrap`: `true` writes `"square"`,
    /// `false` writes `"none"`); `None` removes it so the body inherits it
    /// again.
    pub fn set_wrap(&mut self, wrap: Option<bool>) -> Result<()> {
        let props = self.shape_body_props()?;
        let changed = match wrap {
            Some(value) => {
                let want = if value {
                    TextWrappingValues::Square
                } else {
                    TextWrappingValues::None
                };
                !attr_equals(props, BodyProperties::ATTR_WRAP, &FormatChange::Set(want), enum_value)
            }
            None => attr_present(props, BodyProperties::ATTR_WRAP),
        };
        if !changed {
            return Ok(());
        }
        let mut staged = self.doc.clone();
        let body = body_lens(&mut staged, &self.path)?;
        with_body!(body, lens => apply_wrap(lens, wrap))?;
        *self.doc = staged;
        Ok(())
    }

    /// Sets the inner text margins in EMU; `None` removes all four so the
    /// body inherits them again. A negative inset is
    /// [`Error::ValueOutOfRange`] and leaves the package byte-identical.
    pub fn set_insets(&mut self, insets: Option<Insets>) -> Result<()> {
        if let Some(insets) = insets {
            insets.validate()?;
        }
        let props = self.shape_body_props()?;
        let fields = insets.unwrap_or_default();
        let changed = [
            (BodyProperties::ATTR_L_INS, fields.left),
            (BodyProperties::ATTR_T_INS, fields.top),
            (BodyProperties::ATTR_R_INS, fields.right),
            (BodyProperties::ATTR_B_INS, fields.bottom),
        ]
        .into_iter()
        .any(|(attr, value)| match value {
            Some(value) => {
                !attr_equals(props, attr, &FormatChange::Set(value), int)
            }
            None => attr_present(props, attr),
        });
        if !changed {
            return Ok(());
        }
        let mut staged = self.doc.clone();
        let body = body_lens(&mut staged, &self.path)?;
        with_body!(body, lens => apply_insets(lens, fields))?;
        *self.doc = staged;
        Ok(())
    }

    /// Sets the vertical anchor (`a:bodyPr@anchor`); `None` removes it so
    /// the body inherits it again.
    pub fn set_anchor(&mut self, anchor: Option<TextAnchoringTypeValues>) -> Result<()> {
        let props = self.shape_body_props()?;
        let changed = match anchor {
            Some(value) => !attr_equals(
                props,
                BodyProperties::ATTR_ANCHOR,
                &FormatChange::Set(value),
                enum_value,
            ),
            None => attr_present(props, BodyProperties::ATTR_ANCHOR),
        };
        if !changed {
            return Ok(());
        }
        let mut staged = self.doc.clone();
        let body = body_lens(&mut staged, &self.path)?;
        with_body!(body, lens => apply_anchor(lens, anchor))?;
        *self.doc = staged;
        Ok(())
    }

    /// Sets horizontal anchor centering (`a:bodyPr@anchorCtr`); `None`
    /// removes it so the body inherits it again.
    pub fn set_anchor_center(&mut self, center: Option<bool>) -> Result<()> {
        let props = self.shape_body_props()?;
        let changed = match center {
            Some(value) => {
                !attr_equals(
                    props,
                    BodyProperties::ATTR_ANCHOR_CTR,
                    &FormatChange::Set(value),
                    parse_bool,
                )
            }
            None => attr_present(props, BodyProperties::ATTR_ANCHOR_CTR),
        };
        if !changed {
            return Ok(());
        }
        let mut staged = self.doc.clone();
        let body = body_lens(&mut staged, &self.path)?;
        with_body!(body, lens => apply_anchor_center(lens, center))?;
        *self.doc = staged;
        Ok(())
    }

    /// Sets the body rotation in 60000ths of a degree (`a:bodyPr@rot`;
    /// `ST_Angle`, the full `i32` range); `None` removes it so the body
    /// inherits it again.
    pub fn set_rotation(&mut self, rotation: Option<i32>) -> Result<()> {
        let props = self.shape_body_props()?;
        let changed = match rotation {
            Some(value) => {
                !attr_equals(props, BodyProperties::ATTR_ROT, &FormatChange::Set(value), int)
            }
            None => attr_present(props, BodyProperties::ATTR_ROT),
        };
        if !changed {
            return Ok(());
        }
        let mut staged = self.doc.clone();
        let body = body_lens(&mut staged, &self.path)?;
        with_body!(body, lens => apply_rotation(lens, rotation))?;
        *self.doc = staged;
        Ok(())
    }

    /// Sets the autofit choice, replacing the existing one (at most one of
    /// `a:noAutofit`/`a:normAutofit`/`a:spAutoFit` is ever present); `None`
    /// removes all three so the body inherits the choice again. Other
    /// `a:bodyPr` children (`a:prstTxWarp`, `a:scene3d`, `a:extLst`, …)
    /// are kept. An out-of-range normal scale is
    /// [`Error::ValueOutOfRange`] and leaves the package byte-identical.
    pub fn set_autofit(&mut self, autofit: Option<AutofitSpec>) -> Result<()> {
        if let Some(autofit) = &autofit {
            autofit.validate()?;
        }
        let props = self.shape_body_props()?;
        let changed = match &autofit {
            Some(autofit) => !autofit_matches(props, autofit),
            None => autofit_present(props),
        };
        if !changed {
            return Ok(());
        }
        let mut staged = self.doc.clone();
        let body = body_lens(&mut staged, &self.path)?;
        with_body!(body, lens => apply_autofit(lens, autofit.as_ref()))?;
        *self.doc = staged;
        Ok(())
    }
}

fn apply_vertical<E: ElementSpec>(
    mut lens: LensMut<'_, E>,
    vertical: Option<TextVerticalValues>,
) -> Result<()>
where
    BodyProperties: ChildOf<E>,
{
    let mut view = dml::BodyPropertiesViewMut(lens.get_or_insert::<BodyProperties>()?);
    match vertical {
        Some(value) => view.set_vertical(value)?,
        None => {
            view.remove_vertical()?;
        }
    }
    Ok(())
}

fn apply_wrap<E: ElementSpec>(mut lens: LensMut<'_, E>, wrap: Option<bool>) -> Result<()>
where
    BodyProperties: ChildOf<E>,
{
    let mut view = dml::BodyPropertiesViewMut(lens.get_or_insert::<BodyProperties>()?);
    match wrap {
        Some(true) => view.set_wrap(TextWrappingValues::Square)?,
        Some(false) => view.set_wrap(TextWrappingValues::None)?,
        None => {
            view.remove_wrap()?;
        }
    }
    Ok(())
}

fn apply_insets<E: ElementSpec>(mut lens: LensMut<'_, E>, insets: Insets) -> Result<()>
where
    BodyProperties: ChildOf<E>,
{
    let mut view = dml::BodyPropertiesViewMut(lens.get_or_insert::<BodyProperties>()?);
    match insets.left {
        Some(value) => view.set_left_inset(value)?,
        None => {
            view.remove_left_inset()?;
        }
    }
    match insets.top {
        Some(value) => view.set_top_inset(value)?,
        None => {
            view.remove_top_inset()?;
        }
    }
    match insets.right {
        Some(value) => view.set_right_inset(value)?,
        None => {
            view.remove_right_inset()?;
        }
    }
    match insets.bottom {
        Some(value) => view.set_bottom_inset(value)?,
        None => {
            view.remove_bottom_inset()?;
        }
    }
    Ok(())
}

fn apply_anchor<E: ElementSpec>(
    mut lens: LensMut<'_, E>,
    anchor: Option<TextAnchoringTypeValues>,
) -> Result<()>
where
    BodyProperties: ChildOf<E>,
{
    let mut view = dml::BodyPropertiesViewMut(lens.get_or_insert::<BodyProperties>()?);
    match anchor {
        Some(value) => view.set_anchor(value)?,
        None => {
            view.remove_anchor()?;
        }
    }
    Ok(())
}

fn apply_anchor_center<E: ElementSpec>(mut lens: LensMut<'_, E>, center: Option<bool>) -> Result<()>
where
    BodyProperties: ChildOf<E>,
{
    let mut view = dml::BodyPropertiesViewMut(lens.get_or_insert::<BodyProperties>()?);
    match center {
        Some(value) => view.set_anchor_center(value)?,
        None => {
            view.remove_anchor_center()?;
        }
    }
    Ok(())
}

fn apply_rotation<E: ElementSpec>(mut lens: LensMut<'_, E>, rotation: Option<i32>) -> Result<()>
where
    BodyProperties: ChildOf<E>,
{
    let mut view = dml::BodyPropertiesViewMut(lens.get_or_insert::<BodyProperties>()?);
    match rotation {
        Some(value) => view.set_rotation(value)?,
        None => {
            view.remove_rotation()?;
        }
    }
    Ok(())
}

fn apply_autofit<E: ElementSpec>(
    mut lens: LensMut<'_, E>,
    autofit: Option<&AutofitSpec>,
) -> Result<()>
where
    BodyProperties: ChildOf<E>,
{
    let mut props = lens.get_or_insert::<BodyProperties>()?;
    remove_choices(&mut props, &AUTOFIT);
    match autofit {
        None => {}
        Some(AutofitSpec::None) => drop(props.insert::<NoAutoFit>()?),
        Some(AutofitSpec::Shape) => drop(props.insert::<ShapeAutoFit>()?),
        Some(AutofitSpec::Normal { font_scale, line_space_reduction }) => {
            let mut normal = NormalAutoFitViewMut(props.insert::<NormalAutoFit>()?);
            if let Some(value) = font_scale {
                normal.set_font_scale(DmlPercent::Thousandths(*value))?;
            }
            if let Some(value) = line_space_reduction {
                normal.set_line_space_reduction(DmlPercent::Thousandths(*value))?;
            }
        }
    }
    Ok(())
}
