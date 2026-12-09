//! Decodes ordered JSON objects without collapsing duplicate keys.

use std::collections::HashSet;
use std::fmt;

use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};

use super::super::data::{duplicate_key, missing_key, pointer, unknown_key, wrong_type};
use super::super::{Data, DataError, DataErrorCode, SlideData, Value};

enum Json {
    Text(String),
    Bool(bool),
    Array(Vec<Self>),
    Object(Vec<(String, Self)>),
    Unsupported,
}

impl<'de> Deserialize<'de> for Json {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(JsonVisitor)
    }
}

struct JsonVisitor;

impl<'de> Visitor<'de> for JsonVisitor {
    type Value = Json;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON value")
    }

    fn visit_unit<E: de::Error>(self) -> Result<Json, E> {
        Ok(Json::Unsupported)
    }

    fn visit_i64<E: de::Error>(self, _: i64) -> Result<Json, E> {
        Ok(Json::Unsupported)
    }

    fn visit_u64<E: de::Error>(self, _: u64) -> Result<Json, E> {
        Ok(Json::Unsupported)
    }

    fn visit_f64<E: de::Error>(self, _: f64) -> Result<Json, E> {
        Ok(Json::Unsupported)
    }

    fn visit_bool<E: de::Error>(self, value: bool) -> Result<Json, E> {
        Ok(Json::Bool(value))
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<Json, E> {
        Ok(Json::Text(value.into()))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Json, A::Error> {
        let mut items = Vec::new();
        while let Some(item) = seq.next_element()? {
            items.push(item);
        }
        Ok(Json::Array(items))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Json, A::Error> {
        let mut entries = Vec::new();
        while let Some(entry) = map.next_entry()? {
            entries.push(entry);
        }
        Ok(Json::Object(entries))
    }
}

impl Data {
    /// Parses template data from JSON, preserving field order and reporting
    /// syntax errors or all shape errors with their JSON Pointers.
    pub fn from_json(s: &str) -> Result<Self, Vec<DataError>> {
        let input: Json = serde_json::from_str(s).map_err(|error| {
            vec![DataError::new(
                "",
                DataErrorCode::InvalidJson,
                error.to_string(),
            )]
        })?;
        let mut errors = Vec::new();
        input.check_duplicates("", &mut errors);
        let slides = read_data(input, &mut errors);
        if errors.is_empty() {
            Ok(Self { slides })
        } else {
            Err(errors)
        }
    }
}

impl Json {
    fn check_duplicates(&self, path: &str, errors: &mut Vec<DataError>) {
        match self {
            Self::Object(entries) => {
                let mut seen = HashSet::new();
                for (key, value) in entries {
                    let child = pointer(path, key);
                    if !seen.insert(key.as_str()) {
                        errors.push(duplicate_key(&child));
                    }
                    value.check_duplicates(&child, errors);
                }
            }
            Self::Array(items) => {
                for (i, item) in items.iter().enumerate() {
                    item.check_duplicates(&format!("{path}/{i}"), errors);
                }
            }
            _ => {}
        }
    }
}

fn read_data(input: Json, errors: &mut Vec<DataError>) -> Vec<SlideData> {
    let Json::Object(entries) = input else {
        errors.push(wrong_type("", "an object"));
        return Vec::new();
    };
    let mut seen_slides = false;
    let mut slides = Vec::new();
    for (key, value) in entries {
        if key != "slides" {
            errors.push(unknown_key(&pointer("", &key)));
            continue;
        }
        seen_slides = true;
        match value {
            Json::Array(items) => {
                for (i, item) in items.into_iter().enumerate() {
                    if let Some(slide) = read_slide(item, &format!("/slides/{i}"), errors) {
                        slides.push(slide);
                    }
                }
            }
            _ => errors.push(wrong_type("/slides", "an array")),
        }
    }
    if !seen_slides {
        errors.push(missing_key("/slides"));
    }
    slides
}

fn read_slide(input: Json, path: &str, errors: &mut Vec<DataError>) -> Option<SlideData> {
    let Json::Object(entries) = input else {
        errors.push(wrong_type(path, "an object"));
        return None;
    };
    let mut seen_layout = false;
    let mut layout = None;
    let mut values = Vec::new();
    for (key, value) in entries {
        let child = pointer(path, &key);
        if key == "layout" {
            seen_layout = true;
            match value {
                Json::Text(name) => layout = Some(name),
                _ => errors.push(wrong_type(&child, "a string")),
            }
        } else if let Some(value) = read_value(value, &child, errors) {
            values.push((key, value));
        }
    }
    if !seen_layout {
        errors.push(missing_key(&pointer(path, "layout")));
    }
    layout.map(|layout| SlideData { layout, values })
}

fn read_value(input: Json, path: &str, errors: &mut Vec<DataError>) -> Option<Value> {
    Some(match input {
        Json::Text(value) => Value::Text(value),
        Json::Bool(value) => Value::Bool(value),
        Json::Array(items) => Value::List(
            items
                .into_iter()
                .enumerate()
                .filter_map(|(i, item)| read_value(item, &format!("{path}/{i}"), errors))
                .collect(),
        ),
        Json::Object(entries) => Value::Object(
            entries
                .into_iter()
                .filter_map(|(key, value)| {
                    read_value(value, &pointer(path, &key), errors).map(|value| (key, value))
                })
                .collect(),
        ),
        Json::Unsupported => {
            errors.push(wrong_type(path, "a string, boolean, array, or object"));
            return None;
        }
    })
}
