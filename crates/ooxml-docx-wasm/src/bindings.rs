use serde_json::json;
use wasm_bindgen::prelude::*;

fn failure(error: crate::BuildError) -> JsValue {
    JsValue::from_str(&json!(error).to_string())
}

#[wasm_bindgen]
pub fn inspect(bytes: &[u8]) -> Result<String, JsValue> {
    crate::inspect(bytes).map(|info| json!(info).to_string()).map_err(failure)
}

#[wasm_bindgen]
pub fn build(base: Option<Vec<u8>>, plan: &str, media: &[u8]) -> Result<Vec<u8>, JsValue> {
    crate::build_media(base.as_deref(), plan, media).map_err(failure)
}
