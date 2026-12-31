The blank base moved to `crates/ooxml-docx-wasm/blank/` (ADR-0038 M1 unit du1); `parts.txt` stays as the spike's record.
A byte-identical copy of `blank.docx` stays here because `crates/ooxml-docx/tests/doc_props.rs` reads it; the source of truth is `crates/ooxml-docx-wasm/blank/`.
