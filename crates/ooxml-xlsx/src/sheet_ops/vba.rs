//! Removal of the VBA project and its signatures (ADR-0009 §10).
use ooxml_core::opc::{Relationship, Relationships};
use ooxml_core::{Package, RegistryPlan};

use super::Change;
use crate::workbook::{CT_XLAM, CT_XLSM, CT_XLSX, CT_XLTM, CT_XLTX};
use crate::{Error, Result, Workbook};

const PROJECT: &str = "http://schemas.microsoft.com/office/2006/relationships/vbaProject";
const PROJECT_TYPE: &str = "application/vnd.ms-office.vbaProject";
const SIGNATURES: &[(&str, &str)] = &[
    (
        "http://schemas.microsoft.com/office/2006/relationships/vbaProjectSignature",
        "application/vnd.ms-office.vbaProjectSignature",
    ),
    // The 2006 URI in MS-XLSB §2.1.7.57 and the 2014 spelling used by Office.
    (
        "http://schemas.microsoft.com/office/2014/relationships/vbaProjectSignatureAgile",
        "application/vnd.ms-office.vbaProjectSignatureAgile",
    ),
    (
        "http://schemas.microsoft.com/office/2006/relationships/vbaProjectSignatureAgile",
        "application/vnd.ms-office.vbaProjectSignatureAgile",
    ),
    (
        "http://schemas.microsoft.com/office/2020/07/relationships/vbaProjectSignatureV3",
        "application/vnd.ms-office.vbaProjectSignatureV3",
    ),
];

fn target<'a>(
    pkg: &'a Package,
    rels: &Relationships,
    rel: &Relationship,
    mime: &str,
) -> Result<&'a str> {
    let bad = || {
        Error::Malformed(format!(
            "invalid VBA relationship {} ({})",
            rel.id, rel.rel_type
        ))
    };
    let name = rels.resolve(rel).ok_or_else(bad)?;
    let part = pkg.part_name(&name).ok_or_else(bad)?;
    if pkg.content_type(part) != Some(mime)
        || rel.id.trim().is_empty()
        || rels.iter().filter(|r| r.id.trim() == rel.id.trim()).count() != 1
    {
        return Err(bad());
    }
    Ok(part)
}

fn unsupported(part: &str, rel: &Relationship) -> Error {
    Error::StructureBlocked {
        part: part.to_owned(),
        place: format!("unsupported VBA relationship {}", rel.rel_type),
    }
}

impl Workbook {
    /// Removes the VBA project and its legacy, Agile and V3 signatures.
    /// Returns `false` if there is no project. Leaves code names and macro
    /// bindings (VML `x:FmlaMacro` and shape `macro`) intact, so bindings may
    /// dangle. No VBA or signature binary is interpreted.
    ///
    /// Refuses shared workbooks, add-ins and inconsistent project graphs.
    /// After success [`Self::save`] requires `.xlsx` (formerly `.xlsm`) or
    /// `.xltx` (formerly `.xltm`). [`Self::to_bytes`] has no path check.
    pub fn remove_vba_project(&mut self) -> Result<bool> {
        self.structural_guard()?;
        let pkg = &self.pkg;
        let rels = pkg.relationships(&self.workbook_part)?;
        // A project under an unrecognized relationship must not look like a no-op.
        for other in rels.iter().filter(|r| r.rel_type != PROJECT) {
            if other.rel_type.starts_with(PROJECT)
                || other.rel_type.ends_with("/vbaProject")
                || rels.resolve(other).and_then(|name| pkg.content_type(&name))
                    == Some(PROJECT_TYPE)
            {
                return Err(unsupported(&self.workbook_part, other));
            }
        }
        let mut projects = rels.by_type(PROJECT);
        let Some(rel) = projects.next() else {
            return Ok(false);
        };
        if projects.next().is_some() {
            return Err(Error::Malformed("multiple VBA projects".into()));
        }
        let (mime, extension) = match pkg.content_type(&self.workbook_part) {
            Some(CT_XLSM) => (CT_XLSX, "xlsx"),
            Some(CT_XLTM) => (CT_XLTX, "xltx"),
            Some(CT_XLAM) => return Err(Error::AddinNeedsVba),
            _ => {
                return Err(Error::Malformed(
                    "VBA project in an incompatible workbook".into(),
                ));
            }
        };
        let project = target(pkg, &rels, rel, PROJECT_TYPE)?;
        let mut parts = vec![project];
        let signatures = pkg.relationships(project)?;
        let mut seen = std::collections::HashSet::new();
        for sig in signatures.iter() {
            let Some((_, content_type)) = SIGNATURES.iter().find(|(kind, _)| *kind == sig.rel_type)
            else {
                return Err(unsupported(project, sig));
            };
            let part = target(pkg, &signatures, sig, content_type)?;
            if !seen.insert(content_type) {
                return Err(Error::Malformed(format!("invalid VBA signature {part}")));
            }
            if let Some(outgoing) = pkg.relationships(part)?.iter().next() {
                return Err(unsupported(part, outgoing));
            }
            parts.push(part);
        }

        let mut plan = RegistryPlan::new(pkg);
        let removed = plan.remove_parts(pkg, &parts, &[PROJECT])?;
        if removed.relationships.len() != 1 || !removed.kept_targets.is_empty() {
            return Err(Error::Malformed(
                "unexpected relationships to or from VBA parts".into(),
            ));
        }
        plan.remove_unused_default_content_type(pkg, "bin", PROJECT_TYPE)?;
        plan.set_content_type(pkg, &self.workbook_part, mime)?;
        self.finish(plan, Change::default())?;
        self.required_extension = Some(extension);
        Ok(true)
    }
}
