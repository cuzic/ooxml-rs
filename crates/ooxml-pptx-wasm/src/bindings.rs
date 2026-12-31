use ooxml_pptx::{
    Error,
    template::{Data, DataError, Template},
};
use serde_json::{Value, json};
use wasm_bindgen::prelude::*;

fn data_errors(errors: Vec<DataError>) -> Vec<Value> {
    errors
        .into_iter()
        .map(|error| {
            json!({ "path": error.path, "code": error.code.as_str(), "message": error.message })
        })
        .collect()
}

fn failure(error: Error) -> JsValue {
    JsValue::from_str(
        &match error {
            Error::InvalidData(errors) => json!(data_errors(errors)),
            error => json!({ "name": error.kind(), "message": error.to_string() }),
        }
        .to_string(),
    )
}

#[wasm_bindgen]
pub fn analyze(pptx: &[u8]) -> Result<String, JsValue> {
    Template::analyze(pptx)
        .map(|template| template.info_json())
        .map_err(failure)
}

#[wasm_bindgen]
pub fn validate(info: &str, data: &str) -> Result<String, JsValue> {
    let template = Template::from_info_json(info).map_err(failure)?;
    Ok(json!(data_errors(template.validate_json(data))).to_string())
}

#[wasm_bindgen]
pub fn render(pptx: &[u8], data: &str) -> Result<Vec<u8>, JsValue> {
    let template = Template::analyze(pptx).map_err(failure)?;
    let data = Data::from_json(data).map_err(|errors| failure(Error::InvalidData(errors)))?;
    template.render(pptx, &data).map_err(failure)
}

#[cfg(feature = "pptxgenjs")]
fn plan_error(error: crate::BuildError) -> JsValue {
    JsValue::from_str(&json!(error).to_string())
}

#[cfg(feature = "pptxgenjs")]
#[wasm_bindgen]
pub fn inspect(bytes: &[u8]) -> Result<String, JsValue> {
    crate::inspect(bytes).map(|info| json!(info).to_string()).map_err(plan_error)
}

#[cfg(feature = "pptxgenjs")]
#[wasm_bindgen]
pub fn build(base: Option<Vec<u8>>, plan: &str, compressed: Option<bool>, media: Option<Vec<u8>>) -> Result<Vec<u8>, JsValue> {
    crate::build_with_media(base.as_deref(), plan, compressed, media.as_deref().unwrap_or_default()).map_err(plan_error)
}
