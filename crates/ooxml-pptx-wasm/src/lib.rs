//! Native deck plans and Wasm bindings for PowerPoint.
#[cfg(feature = "pptxgenjs")]
mod plan;
#[cfg(feature = "pptxgenjs")]
mod deck;

#[cfg(feature = "pptxgenjs")]
pub use deck::{build, build_with_media, inspect, DeckInfo};
#[cfg(feature = "pptxgenjs")]
pub use plan::BuildError;

#[cfg(target_arch = "wasm32")]
mod bindings;
