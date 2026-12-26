//! Native deck plans and Wasm bindings for PowerPoint.
mod plan;
mod deck;

pub use deck::{build, inspect, DeckInfo};
pub use plan::BuildError;

#[cfg(target_arch = "wasm32")]
mod bindings;
