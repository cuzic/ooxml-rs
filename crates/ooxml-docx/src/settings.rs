//! Document-wide layout settings (ADR-0007 §6.3, ADR-0038 G11).

use core::fmt::NumBuffer;
use ooxml_core::{ChildOf, RawNode, value::parse_on_off};
use ooxml_schema::wml::{DefaultTabStop, EvenAndOddHeaders, NS_W, Settings};

use crate::format::{slot_index, wml_prefix_in_scope};
use crate::names::VAL;
use crate::{Document, Error, Operation, Result};

fn header_flag(val: Option<&str>) -> Option<bool> {
    val.map_or(Some(true), parse_on_off)
}

fn tab_stop(val: Option<&str>) -> Option<u32> {
    val?.trim_ascii().parse().ok()
}

impl Document {
    fn setting<C: ChildOf<Settings>>(&self) -> Option<&RawNode> {
        let [name] = self.settings_parts.as_slice() else { return None };
        self.pkg.parsed_part(name)?.root().elements().find(|e| e.is(C::QNAME))
    }

    /// `settings/w:evenAndOddHeaders` as read (`None` if absent).
    pub fn even_and_odd_headers(&self) -> Option<bool> {
        header_flag(self.setting::<EvenAndOddHeaders>()?.attr(VAL))
    }

    /// Writes `<w:evenAndOddHeaders/>` (on) or `w:val="false"` (off).
    pub fn set_even_and_odd_headers(&mut self, on: bool) -> Result<()> {
        self.write_gate_for(Operation::Format)?;
        // Resolve relationships before writing so a failure leaves the package intact.
        let rels = self.pkg.relationships(self.main_part_name())?;
        self.write_setting::<EvenAndOddHeaders>("w:evenAndOddHeaders", (!on).then_some("false"), |val| {
            header_flag(val) == Some(on)
        })?;
        self.even_and_odd = on;
        self.refresh_section_uses(&rels);
        Ok(())
    }

    /// `settings/w:defaultTabStop/@w:val` in twips, as read.
    pub fn default_tab_stop(&self) -> Option<u32> {
        tab_stop(self.setting::<DefaultTabStop>()?.attr(VAL))
    }

    /// Sets the distance between automatic tab stops in twips.
    pub fn set_default_tab_stop(&mut self, twips: u32) -> Result<()> {
        self.write_gate_for(Operation::Format)?;
        let mut buf = NumBuffer::new();
        self.write_setting::<DefaultTabStop>("w:defaultTabStop", Some(twips.format_into(&mut buf)), |val| {
            tab_stop(val) == Some(twips)
        })
    }

    /// Callers check the operation-specific write gate first.
    pub(crate) fn write_setting<C: ChildOf<Settings>>(
        &mut self,
        name: &'static str,
        value: Option<&str>,
        unchanged: impl FnOnce(Option<&str>) -> bool,
    ) -> Result<()> {
        let part = match self.settings_parts.as_slice() {
            [] => return Err(Error::NoSettingsPart),
            [one] => one,
            _ => return Err(Error::AmbiguousSettings),
        };
        let mut settings = self.pkg.xml_part_mut(part)?.lens_mut::<Settings>()?;
        let first = {
            let mut found = settings.node().elements().filter(|e| e.is(C::QNAME));
            let first = found.next();
            if found.next().is_some() {
                return Err(Error::DuplicateSetting { name });
            }
            first
        };
        if let Some(child) = first {
            if unchanged(child.attr(VAL)) {
                return Ok(());
            }
            let mut child = settings.child_mut::<C>().expect("exists");
            if let Some(v) = value {
                child.set_attr(VAL, v)?;
            } else {
                child.remove_attr(VAL)?;
            }
        } else {
            let idx = slot_index::<Settings>(settings.node(), C::QNAME);
            settings.check_insert_at::<C>(idx)?;
            if !wml_prefix_in_scope(settings.node(), &[]) {
                return Err(Error::Core(ooxml_core::Error::NamespaceNotInScope(NS_W.into())));
            }
            let mut child = settings.insert::<C>()?;
            if let Some(v) = value {
                child.set_attr(VAL, v)?;
            }
        }
        Ok(())
    }
}
