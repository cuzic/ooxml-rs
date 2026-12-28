//! `cargo xtask pptxgenjs-schema [--check]`: writes the deck plan JSON Schema
//! (ADR-0037 §1), generated from the `ooxml-pptx-wasm` plan types, into
//! `packages/pptx/test/plan.schema.json`. `--check` fails when the file drifts.

use std::path::Path;

use crate::Res;

const SCHEMA_FILE: &str = "packages/pptx/test/plan.schema.json";

pub fn run(root: &Path, check: bool) -> Res<bool> {
    let content = ooxml_pptx_wasm::plan_schema_json();
    let path = root.join(SCHEMA_FILE);
    if std::fs::read_to_string(&path).ok().as_deref() == Some(content.as_str()) {
        if check {
            eprintln!("pptxgenjs-schema --check: {SCHEMA_FILE} is up to date");
        }
        return Ok(true);
    }
    if check {
        eprintln!("out of date: {SCHEMA_FILE} (run `cargo xtask pptxgenjs-schema`)");
        return Ok(false);
    }
    std::fs::write(&path, &content)?;
    eprintln!("wrote {SCHEMA_FILE}");
    Ok(true)
}
