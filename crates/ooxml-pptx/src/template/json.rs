//! The JSON wire format for template analysis and schema generation.

mod input;

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::{Field, FieldType, Layout, Problem, Template};
use crate::{Error, LayoutRef, Result};

impl Template {
    /// Generates the structural JSON Schema (draft 2020-12) for template data.
    pub fn json_schema(&self) -> String {
        Value::Object(self.schema()).to_string()
    }

    fn schema(&self) -> Map<String, Value> {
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
        let info: Info = serde_json::from_str(s)
            .map_err(|error| Error::InvalidTemplateInfo(error.to_string()))?;
        let mut names = HashSet::new();
        let mut layouts = Vec::new();
        for (slide_index, layout) in info.layouts.into_iter().enumerate() {
            if !names.insert(layout.name.clone()) {
                return Err(Error::InvalidTemplateInfo(format!(
                    "duplicate layout {:?}",
                    layout.name,
                )));
            }
            let fields = read_fields(layout.fields)?;
            layouts.push(Layout {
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
                fields,
            });
        }
        Ok(Self {
            layouts,
            problems: info.problems,
            fingerprint: None,
            bodies: Vec::new(),
        })
    }
}

fn object_schema(properties: Map<String, Value>) -> Map<String, Value> {
    let required: Vec<_> = properties.keys().cloned().map(Value::String).collect();
    Map::from_iter([
        ("type".into(), json!("object")),
        ("required".into(), Value::Array(required)),
        ("additionalProperties".into(), Value::Bool(false)),
        ("properties".into(), Value::Object(properties)),
    ])
}

fn layout_schema(layout: &Layout) -> Value {
    let properties = std::iter::once((
        "layout".into(),
        json!({ "type": "string", "enum": [&layout.name] }),
    ))
    .chain(field_properties(
        layout.fields.iter().filter(|field| field.name != "layout"),
    ))
    .collect();
    let mut schema = object_schema(properties);
    if let Some(description) = &layout.description {
        schema.insert("description".into(), json!(description));
    }
    Value::Object(schema)
}

fn field_properties<'a>(
    fields: impl Iterator<Item = &'a Field> + 'a,
) -> impl Iterator<Item = (String, Value)> + 'a {
    fields.map(|field| (field.name.clone(), field_schema(field)))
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
            "items": object_schema(field_properties(fields.iter()).collect()),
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
#[serde(deny_unknown_fields)]
struct Info {
    layouts: Vec<LayoutInfo>,
    problems: Vec<Problem>,
    schema: Map<String, Value>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LayoutInfo {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    slide_layout: Option<SlideLayoutInfo>,
    fields: Vec<FieldInfo>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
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
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FieldInfo {
    name: String,
    #[serde(rename = "type")]
    ty: FieldKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    single_line: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    properties: Option<Vec<FieldInfo>>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum FieldKind {
    Text,
    Bool,
    TextList,
    ObjectList,
}

impl From<&Field> for FieldInfo {
    fn from(field: &Field) -> Self {
        let (ty, properties) = match &field.ty {
            FieldType::Text => (FieldKind::Text, None),
            FieldType::Bool => (FieldKind::Bool, None),
            FieldType::TextList => (FieldKind::TextList, None),
            FieldType::ObjectList(fields) => (
                FieldKind::ObjectList,
                Some(fields.iter().map(Self::from).collect()),
            ),
        };
        Self {
            name: field.name.clone(),
            ty,
            description: field.description.clone(),
            single_line: field.single_line,
            properties,
        }
    }
}

fn read_fields(infos: Vec<FieldInfo>) -> Result<Vec<Field>> {
    let mut names = HashSet::new();
    let mut fields = Vec::new();
    for info in infos {
        if !names.insert(info.name.clone()) {
            return Err(Error::InvalidTemplateInfo(format!(
                "duplicate field {:?}",
                info.name,
            )));
        }
        let ty = match (info.ty, info.properties) {
            (FieldKind::Text, None) => FieldType::Text,
            (FieldKind::Bool, None) => FieldType::Bool,
            (FieldKind::TextList, None) => FieldType::TextList,
            (FieldKind::ObjectList, Some(properties)) => {
                FieldType::ObjectList(read_fields(properties)?)
            }
            _ => {
                return Err(Error::InvalidTemplateInfo(format!(
                    "field {:?} must have properties exactly when its type is objectList",
                    info.name,
                )));
            }
        };
        fields.push(Field {
            name: info.name,
            ty,
            description: info.description,
            single_line: info.single_line,
            occurrences: Vec::new(),
        });
    }
    Ok(fields)
}
