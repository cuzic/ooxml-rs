//! Native deck plans and Wasm bindings for PowerPoint.
#[cfg(feature = "pptxgenjs")]
mod plan;
#[cfg(feature = "pptxgenjs")]
mod deck;
#[cfg(feature = "pptxgenjs")]
mod schema;

#[cfg(feature = "pptxgenjs")]
pub use deck::{build, inspect, DeckInfo};
#[cfg(feature = "pptxgenjs")]
pub use plan::BuildError;
#[cfg(feature = "pptxgenjs")]
pub use schema::{plan_schema, plan_schema_json};

#[cfg(target_arch = "wasm32")]
mod bindings;
