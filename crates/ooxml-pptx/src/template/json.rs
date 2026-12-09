//! The JSON wire format for template analysis and schema generation.

mod input;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::{Field, FieldType, Layout, Problem, Template};
use crate::{Error, LayoutRef, Result};

impl Template {
    /// Generates the structural JSON Schema (draft 2020-12) for template data.
    pub fn json_schema(&self) -> String {
        self.schema().to_string()
    }

    fn schema(&self) -> Value {
        let slides = if self.layouts.is_empty() {
            json!({ "type": "array", "description": "The template has no layouts; no data is valid." })
        } else {
            let layouts: Vec<_> = self.layouts.iter().map(layout_schema).collect();
            json!({ "type": "array", "items": { "anyOf": layouts } })
        };
        object_schema(Map::from_iter([("slides".into(), slides)]))
    }

    /// Serializes layout and problem metadata together with the data schema.
    pub fn info_json(&self) -> String {
        let info = Info {
            layouts: self.layouts.iter().map(LayoutInfo::from).collect(),
            problems: self.problems.clone(),
            schema: self.schema(),
        };
        serde_json::to_string(&info).expect("template info consists of JSON types")
    }

    /// Rebuilds the validation metadata from an [info JSON](Self::info_json) string.
    ///
    /// The resulting template has no source fingerprint or render locations.
    pub fn from_info_json(s: &str) -> Result<Self> {
        let info: Info = serde_json::from_str(s).map_err(|error| {
            Error::Core(ooxml_core::Error::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                error,
            )))
        })?;
        Ok(Self {
            layouts: info
                .layouts
                .into_iter()
                .enumerate()
                .map(|(slide_index, layout)| Layout {
                    name: layout.name,
                    description: layout.description,
                    slide_index,
                    slide_layout: layout.slide_layout.map(|reference| LayoutRef {
                        master_index: 0,
                        master_part: String::new(),
                        part: String::new(),
                        name: reference.name,
                        layout_type: reference.layout_type,
                    }),
                    fields: layout.fields.into_iter().map(Field::from).collect(),
                })
                .collect(),
            problems: info.problems,
            fingerprint: None,
            bodies: Vec::new(),
        })
    }
}

fn object_schema(properties: Map<String, Value>) -> Value {
    let required: Vec<_> = properties.keys().cloned().collect();
    json!({
        "type": "object",
        "required": required,
        "additionalProperties": false,
        "properties": properties,
    })
}

fn layout_schema(layout: &Layout) -> Value {
    let properties = std::iter::once((
        "layout".into(),
        json!({ "type": "string", "enum": [&layout.name] }),
    ))
    .chain(field_properties(&layout.fields))
    .collect();
    let mut schema = object_schema(properties);
    if let Some(description) = &layout.description {
        schema["description"] = json!(description);
    }
    schema
}

fn field_properties(fields: &[Field]) -> impl Iterator<Item = (String, Value)> + '_ {
    fields
        .iter()
        .map(|field| (field.name.clone(), field_schema(field)))
}

fn field_schema(field: &Field) -> Value {
    let mut schema = match &field.ty {
        FieldType::Text => json!({ "type": "string" }),
        FieldType::Bool => json!({ "type": "boolean" }),
        FieldType::TextList => {
            let description = if field.single_line {
                "non-empty, single-line"
            } else {
                "non-empty"
            };
            json!({ "type": "array", "items": { "type": "string", "description": description } })
        }
        FieldType::ObjectList(fields) => json!({
            "type": "array",
            "items": object_schema(field_properties(fields).collect()),
        }),
    };
    let description = match (
        &field.description,
        field.single_line && field.ty == FieldType::Text,
    ) {
        (Some(description), true) => Some(format!("{description}\nUse a single line.")),
        (None, true) => Some("Use a single line.".into()),
        (description, false) => description.clone(),
    };
    if let Some(description) = description {
        schema["description"] = json!(description);
    }
    schema
}

#[derive(Serialize, Deserialize)]
struct Info {
    layouts: Vec<LayoutInfo>,
    problems: Vec<Problem>,
    schema: Value,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LayoutInfo {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    slide_layout: Option<SlideLayoutInfo>,
    fields: Vec<FieldInfo>,
}

#[derive(Serialize, Deserialize)]
struct SlideLayoutInfo {
    name: Option<String>,
    #[serde(rename = "type")]
    layout_type: Option<String>,
}

impl From<&Layout> for LayoutInfo {
    fn from(layout: &Layout) -> Self {
        Self {
            name: layout.name.clone(),
            description: layout.description.clone(),
            slide_layout: layout
                .slide_layout
                .as_ref()
                .map(|reference| SlideLayoutInfo {
                    name: reference.name.clone(),
                    layout_type: reference.layout_type.clone(),
                }),
            fields: layout.fields.iter().map(FieldInfo::from).collect(),
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FieldInfo {
    name: String,
    #[serde(flatten)]
    ty: FieldKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    single_line: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "type", content = "properties", rename_all = "camelCase")]
enum FieldKind {
    Text,
    Bool,
    TextList,
    ObjectList(Vec<FieldInfo>),
}

impl From<&Field> for FieldInfo {
    fn from(field: &Field) -> Self {
        Self {
            name: field.name.clone(),
            ty: match &field.ty {
                FieldType::Text => FieldKind::Text,
                FieldType::Bool => FieldKind::Bool,
                FieldType::TextList => FieldKind::TextList,
                FieldType::ObjectList(fields) => {
                    FieldKind::ObjectList(fields.iter().map(Self::from).collect())
                }
            },
            description: field.description.clone(),
            single_line: field.single_line,
        }
    }
}

impl From<FieldInfo> for Field {
    fn from(field: FieldInfo) -> Self {
        Self {
            name: field.name,
            ty: match field.ty {
                FieldKind::Text => FieldType::Text,
                FieldKind::Bool => FieldType::Bool,
                FieldKind::TextList => FieldType::TextList,
                FieldKind::ObjectList(fields) => {
                    FieldType::ObjectList(fields.into_iter().map(Self::from).collect())
                }
            },
            description: field.description,
            single_line: field.single_line,
            occurrences: Vec::new(),
        }
    }
}
