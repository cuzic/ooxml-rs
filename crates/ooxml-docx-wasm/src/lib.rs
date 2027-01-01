//! Native document plans and Wasm bindings for Word (ADR-0038 §1).
mod doc;
mod plan;

pub use doc::{DocInfo, build, build_media, inspect};
pub use plan::BuildError;

#[cfg(target_arch = "wasm32")]
mod bindings;
